//! Install files too large to hold in memory, fetched in parts.
//!
//! 90 of Diablo Immortal's 94 GiB are 116 files of 800 MB. Fetched whole, 32
//! at a time, they need more memory than most machines have.

use std::io::Write;
use std::ops::Range;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use futures_util::{stream, StreamExt};

use super::{Options, Source};
use crate::tact::archive::byte_range;
use crate::tact::blte;
use crate::tact::cdn::Kind;
use crate::tact::manifest::InstallEntry;
use crate::tact::storage::EKey;
use crate::text::hex;

/// From this size a loose file is fetched in parts.
pub(super) const LARGE: u32 = 64 << 20;

/// What one request asks for, give or take a chunk.
const PART: usize = 4 << 20;

/// Chunks of a BLTE file that are fetched and decoded together.
#[derive(Debug, PartialEq, Eq)]
struct Part {
    bytes: Range<usize>,
    /// A chunk table of its own, so that it decodes as a file would.
    table: Vec<u8>,
}

/// Fetch `entry` to `path`. `progress` hears the decoded bytes of each part.
/// `path` is replaced once the whole file matches its content key; a dropped
/// future leaves nothing behind.
pub(super) async fn fetch(
    Source { http, client }: Source<'_>,
    entry: &InstallEntry,
    ekey: &EKey,
    path: &Path,
    options: &Options,
    mut progress: impl FnMut(u64),
) -> Result<(), String> {
    let name = hex(ekey);
    let get = |bytes: Range<usize>| {
        let name = &name;
        async move {
            let range = u32::try_from(bytes.start)
                .ok()
                .zip(u32::try_from(bytes.len()).ok())
                .and_then(|(start, len)| byte_range(start, len))
                .ok_or_else(|| format!("no request can ask for bytes {bytes:?} of {name}"))?;
            client.fetch_range(http, name, &range).await.map_err(|e| crate::error::chain(&e))
        }
    };

    let start = get(0..8).await?;
    let header_size = match (start.get(..4), start.get(4..8)) {
        (Some(b"BLTE"), Some(size)) => u32::from_be_bytes(size.try_into().expect("four bytes")) as usize,
        _ => return Err(format!("{name} is not a BLTE file")),
    };
    if header_size == 0 {
        let encoded = client.fetch(http, Kind::Data, &name).await.map_err(|e| crate::error::chain(&e))?;
        let decoded = blte::decode(&encoded).map_err(|e| e.to_string())?;
        if md5::compute(&decoded).0 != entry.ckey {
            return Err(format!("{name} does not decode to {}", hex(&entry.ckey)));
        }
        progress(decoded.len() as u64);
        return crate::fsutil::write_atomic_with_mode(path, &decoded, 0o644).map_err(|e| e.to_string());
    }
    // The chunk count has three bytes and a row at most 40.
    if !(12..=12 + 40 * 0xff_ffff).contains(&header_size) {
        return Err(format!("{name} has a chunk table of {header_size} bytes"));
    }
    let table = get(0..header_size).await?;
    if md5::compute(&table).0 != *ekey {
        return Err(format!("the chunk table of {name} does not match its encoding key"));
    }

    let mut fetches = stream::iter(parts(&table)?)
        .map(|part| {
            let get = &get;
            async move {
                options.limit.acquire(part.bytes.len() as u64).await;
                let fetched = || async {
                    let mut encoded = part.table.clone();
                    encoded.extend(get(part.bytes.clone()).await?);
                    Ok::<_, String>(blte::decode(&encoded))
                };
                if let Ok(decoded) = fetched().await? {
                    return Ok(decoded);
                }
                // Damaged on the way. Once more, or 800 MB start over.
                fetched().await?.map_err(|e| e.to_string())
            }
        })
        .buffered(options.concurrency.max(1));

    let failed = |e: std::io::Error| e.to_string();
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new("."))).map_err(failed)?;
    let mut content = md5::Context::new();
    while let Some(decoded) = fetches.next().await {
        let decoded = decoded?;
        content.consume(&decoded);
        temp.write_all(&decoded).map_err(failed)?;
        progress(decoded.len() as u64);
    }
    let actual = content.finalize().0;
    if actual != entry.ckey {
        return Err(format!("decoded to {} but the build says {}", hex(&actual), hex(&entry.ckey)));
    }
    temp.as_file().set_permissions(PermissionsExt::from_mode(0o644)).map_err(failed)?;
    temp.as_file().sync_all().map_err(failed)?;
    temp.persist(path).map_err(|e| failed(e.error))?;
    Ok(())
}

/// Cut the file that `table` describes, header included, into parts.
fn parts(table: &[u8]) -> Result<Vec<Part>, String> {
    let chunks: Vec<usize> = blte::chunks(table).map_err(|e| e.to_string())?.map(|chunk| chunk.compressed).collect();
    let stride = (table.len() - 12) / chunks.len();
    let mut parts = Vec::new();
    let (mut first, mut start, mut end) = (0, table.len(), table.len());
    for (index, compressed) in chunks.iter().enumerate() {
        end += compressed;
        if end - start < PART && index + 1 < chunks.len() {
            continue;
        }
        let rows = &table[12 + first * stride..12 + (index + 1) * stride];
        #[allow(clippy::cast_possible_truncation, reason = "no more than the table it is cut from")]
        let (size, count) = ((12 + rows.len()) as u32, (index + 1 - first) as u32);
        let mut own = b"BLTE".to_vec();
        own.extend(size.to_be_bytes());
        own.push(table[8]);
        own.extend(&count.to_be_bytes()[1..]);
        own.extend(rows);
        parts.push(Part { bytes: start..end, table: own });
        (first, start) = (index + 1, end);
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A BLTE file of uncompressed chunks.
    fn encode(chunks: &[Vec<u8>]) -> (Vec<u8>, usize) {
        let mut file = b"BLTE".to_vec();
        file.extend((12 + 24 * chunks.len() as u32).to_be_bytes());
        file.push(0x0f);
        file.extend(&(chunks.len() as u32).to_be_bytes()[1..]);
        let stored: Vec<Vec<u8>> = chunks.iter().map(|chunk| [b"N", chunk.as_slice()].concat()).collect();
        for (chunk, stored) in chunks.iter().zip(&stored) {
            file.extend((stored.len() as u32).to_be_bytes());
            file.extend((chunk.len() as u32).to_be_bytes());
            file.extend(md5::compute(stored).0);
        }
        let header = file.len();
        file.extend(stored.concat());
        (file, header)
    }

    #[test]
    fn the_parts_of_a_file_decode_to_the_file() {
        let chunks: Vec<Vec<u8>> = (0..7u8).map(|n| vec![n; 1_500_000]).collect();
        let (file, header) = encode(&chunks);
        let parts = parts(&file[..header]).unwrap();
        assert_eq!(parts.len(), 3);
        let decoded: Vec<u8> = parts
            .iter()
            .flat_map(|part| blte::decode(&[&part.table, &file[part.bytes.clone()]].concat()).unwrap())
            .collect();
        assert_eq!(decoded, chunks.concat());
        assert_eq!(parts.last().unwrap().bytes.end, file.len());
    }

    #[test]
    fn a_part_damaged_on_the_way_does_not_decode() {
        let (mut file, header) = encode(&[vec![1; 1000]]);
        let parts = parts(&file[..header]).unwrap();
        *file.last_mut().unwrap() ^= 1;
        assert!(blte::decode(&[&parts[0].table, &file[parts[0].bytes.clone()]].concat()).is_err());
    }
}
