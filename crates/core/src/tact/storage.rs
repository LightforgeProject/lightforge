//! The local CASC store: bucket indices plus the `data.NNN` archives they
//! point into.
//!
//! The read side of [`crate::tact`]. Not `casc-storage`: its `read` returns
//! an empty `Vec` for every entry of a real install, because the BLTE
//! streaming reader it calls yields nothing.
//!
//! Layout underneath a WoW install:
//!
//! ```text
//! Data/
//! ├── config/          build and CDN configs, plain text
//! └── data/
//!     ├── <bucket><seq>.idx    16 buckets, newest generation wins
//!     └── data.NNN             archives, each with 480 reserved head bytes
//! ```

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::idx::{self, Entry, Index, IdxError, CASC_ENTRY_HEADER};
use crate::text::hex;

/// Full 16-byte encoding key. Indices store only the first 9 bytes.
pub type EKey = [u8; 16];

/// A local CASC store opened for reading. Reads take `&mut self` to cache
/// archive handles: reopening per entry dominates a bulk verify.
pub struct Storage {
    data_dir: PathBuf,
    /// Newest generation per bucket, keyed by bucket number.
    indices: HashMap<u8, Index>,
    /// Open archives, with their length when last looked at.
    archives: HashMap<u16, (File, u64)>,
    /// Newest generations that would not parse, left out of `indices`. Only
    /// [`Storage::open_skipping_damaged`] leaves any here.
    damaged_indices: Vec<PathBuf>,
}

impl std::fmt::Debug for Storage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Storage")
            .field("data_dir", &self.data_dir)
            .field("buckets", &self.indices.len())
            .field("open_archives", &self.archives.len())
            .finish_non_exhaustive()
    }
}

impl Storage {
    /// Open the store under an install root, a `Data` directory, or
    /// `Data/data` itself.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        Self::load(path.as_ref(), false)
    }

    /// [`Storage::open`], leaving out any bucket whose index will not parse
    /// instead of failing: a scan reports them, and a repair replaces them.
    /// [`Storage::damaged_indices`] names them.
    pub fn open_skipping_damaged(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        Self::load(path.as_ref(), true)
    }

    fn load(path: &Path, skip_damaged: bool) -> Result<Self, StorageError> {
        let data_dir = resolve_data_dir(path);
        if !data_dir.is_dir() {
            return Err(StorageError::NotACascStore(data_dir));
        }

        let mut indices = HashMap::new();
        let mut damaged_indices = Vec::new();
        for file in idx::discover(&data_dir)? {
            match Index::load(&file) {
                Ok(index) => {
                    indices.insert(index.bucket(), index);
                }
                Err(e @ IdxError::Io { .. }) => return Err(e.into()),
                Err(_) if skip_damaged => damaged_indices.push(file),
                Err(source) => return Err(StorageError::DamagedIndex { path: file, source }),
            }
        }
        if indices.is_empty() && damaged_indices.is_empty() {
            return Err(StorageError::NoIndices(data_dir));
        }

        Ok(Self { data_dir, indices, archives: HashMap::new(), damaged_indices })
    }

    pub fn damaged_indices(&self) -> &[PathBuf] {
        &self.damaged_indices
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// The bucket indices, ordered by bucket number.
    pub fn indices(&self) -> Vec<&Index> {
        let mut out: Vec<_> = self.indices.values().collect();
        out.sort_by_key(|i| i.bucket());
        out
    }

    /// Entries naming real files, across every bucket. Archive markers are
    /// excluded; see [`Entry::is_archive_marker`].
    pub fn files(&self) -> impl Iterator<Item = &Entry> {
        self.indices().into_iter().flat_map(|i| i.files())
    }

    /// Locate an encoding key without reading its bytes.
    pub fn locate(&self, ekey: &EKey) -> Option<&Entry> {
        let key: [u8; 9] = ekey[..9].try_into().expect("9 of 16 bytes");
        // The bucket is derived from the key, so only one index is consulted.
        let entry = Entry { key, archive_id: 0, offset: 0, size: 0 };
        self.indices.get(&entry.bucket())?.lookup(&key)
    }

    pub fn contains(&self, ekey: &EKey) -> bool {
        self.locate(ekey).is_some()
    }

    /// Read and decode one file by encoding key.
    pub fn read(&mut self, ekey: &EKey) -> Result<Vec<u8>, StorageError> {
        let entry = *self.locate(ekey).ok_or(StorageError::NotFound(*ekey))?;
        self.read_entry(&entry)
    }

    /// [`Storage::read`], refusing bytes that do not hash to `ckey`. For
    /// anything a decision is made from: a wrong file still decodes cleanly.
    pub fn read_verified(&mut self, ekey: &EKey, ckey: &[u8; 16]) -> Result<Vec<u8>, StorageError> {
        let bytes = self.read(ekey)?;
        if *md5::compute(&bytes) != *ckey {
            return Err(StorageError::ContentMismatch { ekey: *ekey, ckey: *ckey });
        }
        Ok(bytes)
    }

    /// Read and decode the file an index entry points at.
    pub fn read_entry(&mut self, entry: &Entry) -> Result<Vec<u8>, StorageError> {
        if entry.is_archive_marker() {
            return Err(StorageError::IsArchiveMarker { archive_id: entry.archive_id });
        }

        let raw = self.read_raw(entry)?;
        let payload = blte_payload(&raw).ok_or(StorageError::NotBlte {
            archive_id: entry.archive_id,
            offset: entry.offset,
        })?;

        super::blte::decode(payload).map_err(|source| StorageError::Decode {
            archive_id: entry.archive_id,
            offset: entry.offset,
            source,
        })
    }

    /// The raw archive bytes for an entry, header and all, undecoded.
    pub fn read_raw(&mut self, entry: &Entry) -> Result<Vec<u8>, StorageError> {
        // Built only on an error: compaction reads every file in the store.
        let data_dir = &self.data_dir;
        let failed = |source| StorageError::Io { path: data_dir.join(archive_name(entry.archive_id)), source };
        let (file, len) = match self.archives.entry(entry.archive_id) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let file = File::open(data_dir.join(archive_name(entry.archive_id))).map_err(failed)?;
                let len = file.metadata().map_err(failed)?.len();
                e.insert((file, len))
            }
        };

        // A corrupt .idx can claim up to 4 GiB; check before allocating it.
        // Looked at again before refusing: a writer may have grown the file.
        let end = u64::from(entry.offset) + u64::from(entry.size);
        if end > *len {
            *len = file.metadata().map_err(failed)?.len();
        }
        if end > *len {
            return Err(StorageError::OutOfBounds {
                archive_id: entry.archive_id,
                offset: entry.offset,
                size: entry.size,
                len: *len,
            });
        }
        file.seek(SeekFrom::Start(u64::from(entry.offset))).map_err(failed)?;
        let mut raw = vec![0u8; entry.size as usize];
        file.read_exact(&mut raw).map_err(failed)?;
        Ok(raw)
    }

    /// Close the cached handle on an archive, so deleting it frees the space now.
    pub fn close_archive(&mut self, archive_id: u16) {
        self.archives.remove(&archive_id);
    }

    /// Counts for the UI and `lightforge casc`.
    pub fn stats(&self) -> Stats {
        let indices = self.indices();
        Stats {
            buckets: indices.len(),
            files: indices.iter().map(|i| i.files().count()).sum(),
            entries: indices.iter().map(|i| i.entries().len()).sum(),
            bytes: indices
                .iter()
                .flat_map(|i| i.files())
                .map(|e| u64::from(e.size))
                .sum(),
        }
    }
}

/// Summary of what a store holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub buckets: usize,
    /// Entries naming real files.
    pub files: usize,
    /// Every index entry, archive markers included.
    pub entries: usize,
    /// Archived bytes, counting each file's CASC header.
    pub bytes: u64,
}

/// The BLTE payload inside an archive slice, with or without the CASC entry
/// header in front of it.
///
/// A real install has 57 headerless aliases: a second entry for the same key,
/// 30 bytes further on and 30 bytes shorter.
pub(crate) fn blte_payload(raw: &[u8]) -> Option<&[u8]> {
    const MAGIC: &[u8; 4] = b"BLTE";
    if raw.len() >= CASC_ENTRY_HEADER + 4 && &raw[CASC_ENTRY_HEADER..CASC_ENTRY_HEADER + 4] == MAGIC {
        return Some(&raw[CASC_ENTRY_HEADER..]);
    }
    if raw.len() >= 4 && &raw[..4] == MAGIC {
        return Some(raw);
    }
    None
}

/// `data.027`: always three digits, matching what Blizzard writes.
pub fn archive_name(archive_id: u16) -> String {
    format!("data.{archive_id:03}")
}

/// The number in an [`archive_name`], `data.1000` and up included.
pub(crate) fn archive_id_of(name: &str) -> Option<u16> {
    let digits = name.strip_prefix("data.")?;
    if digits.len() < 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Accept an install root, a `Data` directory, or `Data/data` itself.
pub(crate) fn resolve_data_dir(path: &Path) -> PathBuf {
    for suffix in [["Data", "data"].as_slice(), ["data"].as_slice(), [].as_slice()] {
        let candidate = suffix.iter().fold(path.to_path_buf(), |p, s| p.join(s));
        if candidate.is_dir() && has_index(&candidate) {
            return candidate;
        }
    }
    path.join("Data").join("data")
}

fn has_index(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut entries| {
        entries.any(|e| {
            e.is_ok_and(|e| idx::parse_file_name(&e.file_name().to_string_lossy()).is_some())
        })
    })
}

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("{0} is not a CASC store")]
    NotACascStore(PathBuf),

    #[error("no .idx files under {0} — the install is incomplete")]
    NoIndices(PathBuf),

    #[error("no entry for encoding key {}", hex(.0))]
    NotFound(EKey),

    #[error("that entry is archive {archive_id}'s marker, not a file")]
    IsArchiveMarker { archive_id: u16 },

    #[error("data.{archive_id:03} has no BLTE payload at offset {offset}")]
    NotBlte { archive_id: u16, offset: u32 },

    #[error("the file stored as {} does not decode to its content key {}", hex(.ekey), hex(.ckey))]
    ContentMismatch { ekey: EKey, ckey: [u8; 16] },

    #[error("data.{archive_id:03} is {len} bytes, too short for {size} bytes at offset {offset}")]
    OutOfBounds { archive_id: u16, offset: u32, size: u32, len: u64 },

    #[error("could not decode the file in data.{archive_id:03} at offset {offset}")]
    Decode {
        archive_id: u16,
        offset: u32,
        #[source]
        source: super::blte::BlteError,
    },

    #[error("{path} is damaged")]
    DamagedIndex {
        path: PathBuf,
        #[source]
        source: IdxError,
    },

    #[error(transparent)]
    Idx(#[from] IdxError),

    #[error("i/o error at {path}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lightforge-storage-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn opening_something_that_is_not_a_store_says_so() {
        let dir = scratch("empty");
        assert!(matches!(
            Storage::open(&dir),
            Err(StorageError::NotACascStore(_) | StorageError::NoIndices(_))
        ));
    }

    #[test]
    fn an_install_root_and_its_data_dir_resolve_to_the_same_place() {
        let root = scratch("resolve");
        let data = root.join("Data").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join(idx::file_name(0, 0)), b"not a real index").unwrap();

        assert_eq!(resolve_data_dir(&root), data);
        assert_eq!(resolve_data_dir(&root.join("Data")), data);
        assert_eq!(resolve_data_dir(&data), data);
    }

    #[test]
    fn a_store_round_trips_an_entry_through_a_real_archive_layout() {
        let dir = scratch("roundtrip");
        let data = dir.join("Data").join("data");
        std::fs::create_dir_all(&data).unwrap();

        // Build an archive the way Blizzard does: reserved head bytes, then a
        // CASC entry header, then a BLTE payload.
        let payload = b"lightforge storage round trip".repeat(40);
        let blte = blte::compress_data_single(payload.clone(), blte::CompressionMode::ZLib, None).unwrap();
        let mut archive = vec![0u8; idx::ARCHIVE_RESERVED];
        let offset = archive.len() as u32;
        archive.extend_from_slice(&[0u8; CASC_ENTRY_HEADER]);
        archive.extend_from_slice(&blte);
        std::fs::write(data.join(archive_name(3)), &archive).unwrap();

        let ekey: EKey = [
            0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01, 0x02, 0x03, 0, 0, 0, 0, 0, 0, 0,
        ];
        let key: [u8; 9] = ekey[..9].try_into().unwrap();
        let entry = Entry {
            key,
            archive_id: 3,
            offset,
            size: (CASC_ENTRY_HEADER + blte.len()) as u32,
        };

        let mut index = Index::new(entry.bucket());
        index.insert(entry);
        index.save_new_generation(&data).unwrap();

        let mut storage = Storage::open(&dir).unwrap();
        assert!(storage.contains(&ekey));
        assert_eq!(storage.locate(&ekey).unwrap().archive_id, 3);
        assert_eq!(storage.read(&ekey).unwrap(), payload);

        let stats = storage.stats();
        assert_eq!((stats.buckets, stats.files), (1, 1));
    }

    #[test]
    fn a_file_that_decodes_to_the_wrong_content_is_refused() {
        let dir = scratch("verified");
        let data = dir.join("Data").join("data");
        let payload = b"the encoding manifest, or so it says".to_vec();
        let ekey: EKey = [0x5a; 16];
        let mut writer = crate::tact::writer::StoreWriter::create(&data).unwrap();
        writer
            .write(&ekey, &blte::compress_data_single(payload.clone(), blte::CompressionMode::None, None).unwrap())
            .unwrap();
        writer.finish().unwrap();

        let mut storage = Storage::open(&dir).unwrap();
        assert_eq!(storage.read_verified(&ekey, &md5::compute(&payload)).unwrap(), payload);
        assert!(matches!(
            storage.read_verified(&ekey, &[0; 16]),
            Err(StorageError::ContentMismatch { .. })
        ));
    }

    #[test]
    fn a_missing_key_and_a_marker_are_distinct_errors() {
        let dir = scratch("errors");
        let data = dir.join("Data").join("data");
        std::fs::create_dir_all(&data).unwrap();

        let marker = Entry::archive_marker(7, 0);
        let mut index = Index::new(marker.bucket());
        index.insert(marker);
        index.save_new_generation(&data).unwrap();

        let mut storage = Storage::open(&dir).unwrap();
        assert!(matches!(
            storage.read(&[0x42; 16]),
            Err(StorageError::NotFound(_))
        ));
        // Reading a marker is a caller mistake, and the message says so: a
        // naive sweep once reported 1968 failures on a healthy install.
        assert!(matches!(
            storage.read_entry(&marker),
            Err(StorageError::IsArchiveMarker { archive_id: 7 })
        ));
    }

    #[test]
    fn an_entry_past_the_end_of_its_archive_is_refused_before_reading() {
        let dir = scratch("bounds");
        let data = dir.join("Data").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join(archive_name(2)), [0u8; 100]).unwrap();

        let entry = Entry { key: [0x11; 9], archive_id: 2, offset: 64, size: u32::MAX };
        let mut index = Index::new(entry.bucket());
        index.insert(entry);
        index.save_new_generation(&data).unwrap();

        let mut storage = Storage::open(&dir).unwrap();
        assert!(matches!(
            storage.read_raw(&entry),
            Err(StorageError::OutOfBounds { archive_id: 2, len: 100, .. })
        ));
    }

    #[test]
    fn a_payload_is_found_with_or_without_the_casc_header() {
        let mut headed = vec![0u8; CASC_ENTRY_HEADER];
        headed.extend_from_slice(b"BLTEpayload");
        assert_eq!(blte_payload(&headed).unwrap(), b"BLTEpayload");

        // The headerless alias form: 57 of these exist in a real install,
        // each sharing a key with a normal entry 30 bytes earlier.
        assert_eq!(blte_payload(b"BLTEpayload").unwrap(), b"BLTEpayload");

        assert!(blte_payload(b"not blte at all").is_none());
        assert!(blte_payload(b"").is_none());
    }

    #[test]
    fn archive_numbers_past_999_read_back() {
        assert_eq!(archive_id_of(&archive_name(1000)), Some(1000));
        assert_eq!(archive_id_of(&archive_name(27)), Some(27));
        assert_eq!(archive_id_of("data.27"), None);
        assert_eq!(archive_id_of("data.0x1"), None);
    }

    #[test]
    fn archive_names_are_three_digits() {
        assert_eq!(archive_name(0), "data.000");
        assert_eq!(archive_name(27), "data.027");
        assert_eq!(archive_name(123), "data.123");
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(32))]
        #[test]
        fn what_the_writer_stores_reads_back_byte_for_byte(
            blobs in proptest::collection::vec((proptest::collection::vec(0u8.., 0..4096), proptest::bool::ANY), 1..24)
        ) {
            let dir = tempfile::tempdir().unwrap();
            let data = dir.path().join("Data").join("data");
            let mut writer = crate::tact::writer::StoreWriter::create(&data).unwrap();
            let mut written = Vec::new();
            for (payload, zlib) in blobs {
                let mode = if zlib { blte::CompressionMode::ZLib } else { blte::CompressionMode::None };
                let encoded = blte::compress_data_single(payload.clone(), mode, None).unwrap();
                // A single-chunk file's encoding key is the MD5 of all of it.
                let ekey: EKey = md5::compute(&encoded).0;
                writer.write(&ekey, &encoded).unwrap();
                written.push((ekey, payload));
            }
            writer.finish().unwrap();

            let mut storage = Storage::open(dir.path()).unwrap();
            for (ekey, payload) in written {
                proptest::prop_assert_eq!(storage.read(&ekey).unwrap(), payload);
            }
        }
    }
}
