//! Key art, logos and icons: fetched, cached and prefetched.

use super::*;

/// Branding straight off disk, for the frame before [`theme`] answers.
///
/// Network-free, tens of milliseconds.
pub async fn cached_theme(
    pipeline: Option<Pipeline>,
    codes: Vec<ProductCode>,
    code: ProductCode,
    known: HashMap<ProductCode, Mark>,
    art: Option<Art>,
) -> Themed {
    let Some(pipeline) = pipeline else {
        return Themed::default();
    };

    // Reads and hashes every image it returns; off the UI thread.
    tokio::task::spawn_blocking(move || {
        let branding = pipeline.cached(&code).map(|branding| Art::reuse(art, branding));
        let manifest = pipeline.cached_manifest();
        let codes = manifest.as_ref().map_or_else(Vec::new, |manifest| with_unsupported(codes, manifest));
        let icons = match &manifest {
            Some(manifest) => marks(
                &known,
                codes.iter().filter_map(|code| Some((code.clone(), pipeline.cached_icon(manifest, code)?.path))),
            ),
            None => HashMap::new(),
        };
        let warm = manifest.as_ref().is_some_and(|manifest| {
            let wants_art = manifest.slot(&code, |t| t.logo.as_ref()).is_some()
                && manifest.slot(&code, |t| t.background.as_ref()).is_some();
            let wants_icons = codes
                .iter()
                .filter(|c| manifest.own_theme(c).is_some_and(|t| t.icon.is_some()))
                .count();
            (!wants_art || branding.is_some()) && icons.len() == wants_icons
        });
        Themed { manifest: manifest.map(Arc::new), branding, icons, warm }
    })
    .await
    .unwrap_or_default()
}

/// `codes`, and the games only the Games page shows.
fn with_unsupported(mut codes: Vec<ProductCode>, manifest: &Manifest) -> Vec<ProductCode> {
    codes.extend(manifest.unsupported.keys().map(|code| ProductCode::from(code.clone())));
    codes
}

/// A mark for each icon file, reusing a decoded one whose file is the same, so
/// a reload decodes only what changed. Blocking.
fn marks(
    known: &HashMap<ProductCode, Mark>,
    found: impl IntoIterator<Item = (ProductCode, PathBuf)>,
) -> HashMap<ProductCode, Mark> {
    found
        .into_iter()
        .map(|(code, path)| {
            let mark = match known.get(&code) {
                Some(mark) if mark.path == path => mark.clone(),
                // Scaled here: the renderer's reduction pixelates.
                _ => Mark::decode(path),
            };
            (code, mark)
        })
        .collect()
}

/// A theming pass: the branding it produced, the manifest it read, and every
/// configured product's bar icon.
///
/// The manifest comes back for the app to keep ([`theme`]).
#[derive(Debug, Default, Clone)]
pub struct Themed {
    pub manifest: Option<Arc<Manifest>>,
    pub branding: Option<Art>,
    pub icons: HashMap<ProductCode, Mark>,
    /// Set by the cache-only pass when the first screen's art was all on disk.
    pub warm: bool,
}

/// A product's decoded mark, beside the file it came from.
///
/// The path tells an identical set of marks from a new one: a pixel handle is
/// a fresh id, and reassigning re-uploads every texture (the band blinks).
#[derive(Debug, Clone)]
pub struct Mark {
    pub path: PathBuf,
    pub handle: Handle,
}

impl Mark {
    pub(crate) fn decode(path: PathBuf) -> Self {
        let handle = crate::art::mark(&path);
        Self { path, handle }
    }

    /// [`Mark::decode`], or `None` for a file that does not decode.
    pub(crate) fn try_decode(path: PathBuf) -> Option<Self> {
        let handle = crate::art::try_mark(&path)?;
        Some(Self { path, handle })
    }
}

/// Whether two icon sets name the same files, regardless of handle identity.
pub fn same_marks(a: &HashMap<ProductCode, Mark>, b: &HashMap<ProductCode, Mark>) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|(code, mark)| b.get(code).is_some_and(|other| other.path == mark.path))
}

/// Nothing, after a wait. The one thing a `Task` cannot express on its own.
pub async fn after(delay: std::time::Duration) {
    tokio::time::sleep(delay).await;
}

/// How many products a prefetch fetches at once.
pub(crate) const PREFETCH_AT_ONCE: usize = 4;

/// [`prefetch`] under a deadline: a start must not be hostage to a network
/// that never answers. What lands in time stays cached; the rest is fetched
/// on demand.
pub async fn prefetch_within(
    budget: std::time::Duration,
    http: Option<Http>,
    pipeline: Option<Pipeline>,
    codes: Vec<ProductCode>,
) -> usize {
    match tokio::time::timeout(budget, prefetch(http, pipeline, codes)).await {
        Ok(cached) => cached,
        Err(_) => {
            crate::trace::mark("prefetch: out of time, opening anyway");
            0
        }
    }
}

/// Fetch every product's artwork into the cache, without decoding any of it.
///
/// So every panel opens from disk on a first run. Not decoded: thirteen 4K
/// backgrounds in memory cost more than [`cached_theme`]'s disk read. Returns
/// how many products have art cached.
pub async fn prefetch(
    http: Option<Http>,
    pipeline: Option<Pipeline>,
    codes: Vec<ProductCode>,
) -> usize {
    let (Some(http), Some(pipeline)) = (http, pipeline) else {
        return 0;
    };
    let manifest = match pipeline.manifest(&http).await {
        Ok(manifest) => manifest,
        Err(e) => {
            crate::trace::mark(format_args!("prefetch: no manifest ({e})"));
            tracing::warn!("artwork: no asset manifest: {}", chain(&e));
            return 0;
        }
    };
    use futures_util::StreamExt;

    let codes = with_unsupported(codes, &manifest);
    // A few at a time (no HTTP/2 here). Each future owns its handles, or
    // `buffer_unordered` fails the higher-ranked `Send` check.
    let manifest = Arc::new(manifest);
    let total = codes.len();
    let cached = futures_util::stream::iter(codes)
        .map(|code| {
            let (http, pipeline, manifest) = (http.clone(), pipeline.clone(), Arc::clone(&manifest));
            async move {
                match pipeline.resolve_with(&http, &manifest, &code).await {
                    // Branding carries the icon; asking again is a round trip.
                    Ok(_) => true,
                    // A hand-off has a mark and no art.
                    Err(_) => {
                        let _ = pipeline.icon(&http, &manifest, &code).await;
                        false
                    }
                }
            }
        })
        .buffer_unordered(PREFETCH_AT_ONCE)
        .filter(|resolved| std::future::ready(*resolved))
        .count()
        .await;
    crate::trace::mark(format_args!("prefetched art for {cached}/{total} products"));
    cached
}

/// Resolve a product's branding, or an empty [`Themed`] when theming isn't
/// configured or the manifest can't be read.
///
/// Pass the session's manifest back in and only the two images are revalidated.
pub async fn theme(
    http: Option<Http>,
    pipeline: Option<Pipeline>,
    manifest: Option<Arc<Manifest>>,
    codes: Vec<ProductCode>,
    code: ProductCode,
    known: HashMap<ProductCode, Mark>,
    art: Option<Art>,
) -> Themed {
    let (Some(http), Some(pipeline)) = (http, pipeline) else {
        crate::trace::mark("theme skipped: no client or no asset source configured");
        return Themed::default();
    };

    let manifest = match manifest {
        Some(cached) => cached,
        None => match pipeline.manifest(&http).await {
            Ok(fresh) => {
                // Only on a fresh manifest.
                let removed = pipeline.prune_cache(&fresh);
                if removed > 0 {
                    crate::trace::mark(format_args!("pruned {removed} stale cached assets"));
                }
                Arc::new(fresh)
            }
            Err(e) => {
                crate::trace::mark(format_args!("manifest fetch failed: {e}"));
                return Themed::default();
            }
        },
    };

    // A product missing from the manifest is not a reason to throw the
    // manifest away, so the branding half fails on its own.
    let branding = match pipeline.resolve_with(&http, &manifest, &code).await {
        Ok(branding) => Some(branding),
        Err(e) => {
            crate::trace::mark(format_args!("branding failed for {}: {e}", code.as_str()));
            None
        }
    };

    let codes = with_unsupported(codes, &manifest);
    // Every product's mark: the bar shows them all. Asked together, each
    // is a revalidation round trip.
    let fetched = futures_util::future::join_all(codes.iter().map(|product| pipeline.icon(&http, &manifest, product))).await;
    let found: Vec<(ProductCode, PathBuf)> = codes
        .into_iter()
        .zip(fetched)
        .filter_map(|(product, fetched)| Some((product, fetched?.path)))
        .collect();

    // Decoded here, off the UI thread, so the dashboard never decodes on
    // draw; see [`crate::art`].
    let decoded = tokio::task::spawn_blocking(move || {
        (branding.map(|branding| Art::reuse(art, branding)), marks(&known, found))
    }).await;
    let Ok((branding, icons)) = decoded else {
        return Themed { manifest: Some(manifest), ..Themed::default() };
    };

    Themed { manifest: Some(manifest), branding, icons, warm: false }
}

#[cfg(test)]
mod mark_tests {
    use super::*;

    fn mark(path: &str) -> Mark {
        Mark { path: PathBuf::from(path), handle: Handle::from_rgba(1, 1, vec![0, 0, 0, 0]) }
    }

    /// An identical set reassigned made the band blink after each switch.
    #[test]
    fn identical_icon_sets_compare_equal_despite_new_handles() {
        let retail = ProductCode::from("wow".to_owned());
        let a = HashMap::from([(retail.clone(), mark("/cache/abc.png"))]);
        let b = HashMap::from([(retail.clone(), mark("/cache/abc.png"))]);
        assert!(same_marks(&a, &b), "same file must compare equal");

        let c = HashMap::from([(retail, mark("/cache/def.png"))]);
        assert!(!same_marks(&a, &c), "a different file must swap");
    }

    #[test]
    fn a_reload_keeps_the_decoded_mark_of_an_unchanged_file() {
        let retail = ProductCode::from("wow".to_owned());
        let known = HashMap::from([(retail.clone(), mark("/cache/abc.png"))]);
        let kept = marks(&known, [(retail.clone(), PathBuf::from("/cache/abc.png"))]);
        assert_eq!(kept[&retail].handle.id(), known[&retail].handle.id());

        let swapped = marks(&known, [(retail.clone(), PathBuf::from("/cache/missing.png"))]);
        assert_ne!(swapped[&retail].handle.id(), known[&retail].handle.id(), "a new file is decoded");
    }

    #[test]
    fn a_changed_set_size_is_not_the_same() {
        let a = HashMap::from([(ProductCode::from("wow".to_owned()), mark("/x.png"))]);
        let b = HashMap::new();
        assert!(!same_marks(&a, &b));
        assert!(!same_marks(&b, &a));
    }
}
