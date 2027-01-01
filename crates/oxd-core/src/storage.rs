use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);
const JOURNAL_NAME: &str = ".oxidact.journal";
const JOURNAL_TEMP_NAME: &str = ".oxidact.journal.tmp";
const JOURNAL_MAGIC: &[u8; 8] = b"OXDTXN01";
const MAX_JOURNAL_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct DocumentStore {
    directory: PathBuf,
}

impl DocumentStore {
    pub fn open(directory: impl AsRef<Path>) -> io::Result<Self> {
        let directory = directory.as_ref().to_path_buf();
        fs::create_dir_all(&directory)?;
        set_private_directory_permissions(&directory)?;
        let store = Self { directory };
        let _lock = store.acquire_lock()?;
        store.recover_journal()?;
        Ok(store)
    }

    pub fn open_default() -> io::Result<Self> {
        Self::open(default_data_directory()?)
    }

    pub fn get(&self, collection: &str, id: &str) -> io::Result<Option<String>> {
        let _lock = self.acquire_lock()?;
        self.recover_journal()?;
        self.get_unlocked(collection, id)
    }

    fn get_unlocked(&self, collection: &str, id: &str) -> io::Result<Option<String>> {
        Self::validate_record_part("collection", collection)?;
        Self::validate_record_part("id", id)?;
        let path = self.record_path(collection, id);
        match fs::read_to_string(path) {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn put(&mut self, collection: &str, id: &str, document: &str) -> io::Result<()> {
        let _lock = self.acquire_lock()?;
        self.recover_journal()?;
        self.put_unlocked(collection, id, document)
    }

    fn put_unlocked(&self, collection: &str, id: &str, document: &str) -> io::Result<()> {
        Self::validate_record_part("collection", collection)?;
        Self::validate_record_part("id", id)?;
        let destination = self.record_path(collection, id);
        let parent = destination
            .parent()
            .expect("record paths always have a parent directory");
        fs::create_dir_all(parent)?;
        set_private_directory_permissions(parent)?;
        let temporary = self.write_temporary(parent, document)?;
        if let Err(error) = replace_file(&temporary, &destination) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        Ok(())
    }

    pub fn insert(&mut self, collection: &str, id: &str, document: &str) -> io::Result<bool> {
        let _lock = self.acquire_lock()?;
        self.recover_journal()?;
        self.insert_unlocked(collection, id, document)
    }

    fn insert_unlocked(&self, collection: &str, id: &str, document: &str) -> io::Result<bool> {
        Self::validate_record_part("collection", collection)?;
        Self::validate_record_part("id", id)?;
        let destination = self.record_path(collection, id);
        let parent = destination
            .parent()
            .expect("record paths always have a parent directory");
        fs::create_dir_all(parent)?;
        set_private_directory_permissions(parent)?;
        let temporary = self.write_temporary(parent, document)?;
        let inserted = match fs::hard_link(&temporary, &destination) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => false,
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                return Err(error);
            }
        };
        let _ = fs::remove_file(temporary);
        Ok(inserted)
    }

    pub fn update(&mut self, collection: &str, id: &str, document: &str) -> io::Result<bool> {
        let _lock = self.acquire_lock()?;
        self.recover_journal()?;
        Self::validate_record_part("collection", collection)?;
        Self::validate_record_part("id", id)?;
        if self.get_unlocked(collection, id)?.is_none() {
            return Ok(false);
        }
        self.put_unlocked(collection, id, document)?;
        Ok(true)
    }

    fn write_temporary(&self, parent: &Path, document: &str) -> io::Result<PathBuf> {
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary = parent.join(format!(".tmp-{}-{sequence}", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        set_private_file_permissions(&mut options);
        let mut file = options.open(&temporary)?;
        if let Err(error) = file
            .write_all(document.as_bytes())
            .and_then(|_| file.sync_all())
        {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        drop(file);
        Ok(temporary)
    }

    pub fn delete(&mut self, collection: &str, id: &str) -> io::Result<bool> {
        let _lock = self.acquire_lock()?;
        self.recover_journal()?;
        self.delete_unlocked(collection, id)
    }

    fn delete_unlocked(&self, collection: &str, id: &str) -> io::Result<bool> {
        Self::validate_record_part("collection", collection)?;
        Self::validate_record_part("id", id)?;
        match fs::remove_file(self.record_path(collection, id)) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Stages a group of document operations and serializes them with other
    /// store operations. Failed closures discard all staged writes. A durable
    /// journal replays a committed transaction after a process interruption.
    /// If applying a persisted journal returns an I/O error, a later store
    /// access retries recovery before serving the operation.
    /// Do not call `DocumentStore` methods from inside `action`; use the
    /// provided transaction handle for all reads and writes in the block.
    pub fn transaction<T>(
        &self,
        action: impl FnOnce(&mut DocumentTransaction<'_>) -> io::Result<T>,
    ) -> io::Result<T> {
        let _lock = self.acquire_lock()?;
        self.recover_journal()?;
        let mut transaction = DocumentTransaction {
            store: self,
            changes: BTreeMap::new(),
        };
        let result = action(&mut transaction)?;
        if !transaction.changes.is_empty() {
            self.write_journal(&transaction.changes)?;
            self.recover_journal()?;
        }
        Ok(result)
    }

    fn acquire_lock(&self) -> io::Result<File> {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true);
        set_private_file_permissions(&mut options);
        let lock = options.open(self.directory.join(".oxidact.lock"))?;
        lock.lock()?;
        Ok(lock)
    }

    fn write_journal(
        &self,
        changes: &BTreeMap<(String, String), Option<String>>,
    ) -> io::Result<()> {
        let path = self.directory.join(JOURNAL_NAME);
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "an unprocessed document transaction journal already exists",
                ))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }

        let temporary = self.directory.join(JOURNAL_TEMP_NAME);
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        set_private_file_permissions(&mut options);
        let mut file = options.open(&temporary)?;
        let write_result = (|| {
            file.write_all(JOURNAL_MAGIC)?;
            write_u64(&mut file, changes.len() as u64)?;
            for ((collection, id), document) in changes {
                write_journal_string(&mut file, collection)?;
                write_journal_string(&mut file, id)?;
                match document {
                    Some(document) => {
                        file.write_all(&[1])?;
                        write_journal_string(&mut file, document)?;
                    }
                    None => file.write_all(&[0])?,
                }
            }
            file.sync_all()?;
            if file.metadata()?.len() > MAX_JOURNAL_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "document transaction exceeds the journal size limit",
                ));
            }
            Ok(())
        })();
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        drop(file);
        if let Err(error) = fs::rename(&temporary, &path) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        sync_directory(&self.directory)?;
        Ok(())
    }

    fn recover_journal(&self) -> io::Result<()> {
        let path = self.directory.join(JOURNAL_NAME);
        let mut file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        if file.metadata()?.len() > MAX_JOURNAL_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "document transaction journal exceeds the size limit",
            ));
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let changes = decode_journal(&bytes)?;
        for ((collection, id), document) in changes {
            match document {
                Some(document) => self.put_unlocked(&collection, &id, &document)?,
                None => {
                    self.delete_unlocked(&collection, &id)?;
                }
            }
        }
        fs::remove_file(path)?;
        sync_directory(&self.directory)
    }

    fn validate_record_part(name: &str, value: &str) -> io::Result<()> {
        if value.is_empty() {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Document {name} cannot be empty"),
            ))
        } else {
            Ok(())
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    fn record_path(&self, collection: &str, id: &str) -> PathBuf {
        if collection == "default" {
            self.directory.join(encode_record_part(id))
        } else {
            self.directory
                .join("collections")
                .join(encode_record_part(collection))
                .join(encode_record_part(id))
        }
    }
}

pub struct DocumentTransaction<'a> {
    store: &'a DocumentStore,
    changes: BTreeMap<(String, String), Option<String>>,
}

impl DocumentTransaction<'_> {
    pub fn get(&self, collection: &str, id: &str) -> io::Result<Option<String>> {
        DocumentStore::validate_record_part("collection", collection)?;
        DocumentStore::validate_record_part("id", id)?;
        let key = (collection.to_string(), id.to_string());
        match self.changes.get(&key) {
            Some(document) => Ok(document.clone()),
            None => self.store.get_unlocked(collection, id),
        }
    }

    pub fn put(&mut self, collection: &str, id: &str, document: &str) -> io::Result<()> {
        DocumentStore::validate_record_part("collection", collection)?;
        DocumentStore::validate_record_part("id", id)?;
        self.changes.insert(
            (collection.to_string(), id.to_string()),
            Some(document.to_string()),
        );
        Ok(())
    }

    pub fn insert(&mut self, collection: &str, id: &str, document: &str) -> io::Result<bool> {
        if self.get(collection, id)?.is_some() {
            return Ok(false);
        }
        self.put(collection, id, document)?;
        Ok(true)
    }

    pub fn update(&mut self, collection: &str, id: &str, document: &str) -> io::Result<bool> {
        if self.get(collection, id)?.is_none() {
            return Ok(false);
        }
        self.put(collection, id, document)?;
        Ok(true)
    }

    pub fn delete(&mut self, collection: &str, id: &str) -> io::Result<bool> {
        if self.get(collection, id)?.is_none() {
            return Ok(false);
        }
        DocumentStore::validate_record_part("collection", collection)?;
        DocumentStore::validate_record_part("id", id)?;
        self.changes
            .insert((collection.to_string(), id.to_string()), None);
        Ok(true)
    }
}

fn encode_record_part(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len() * 2);
    for byte in value.bytes() {
        use std::fmt::Write as _;
        write!(&mut encoded, "{byte:02x}").expect("writing to a String cannot fail");
    }
    encoded
}

fn write_u64(writer: &mut impl Write, value: u64) -> io::Result<()> {
    writer.write_all(&value.to_le_bytes())
}

fn write_journal_string(writer: &mut impl Write, value: &str) -> io::Result<()> {
    let length = u64::try_from(value.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "journal value is too large"))?;
    write_u64(writer, length)?;
    writer.write_all(value.as_bytes())
}

fn decode_journal(bytes: &[u8]) -> io::Result<BTreeMap<(String, String), Option<String>>> {
    let mut cursor = Cursor::new(bytes);
    let mut magic = [0; JOURNAL_MAGIC.len()];
    cursor.read_exact(&mut magic)?;
    if &magic != JOURNAL_MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid document transaction journal header",
        ));
    }

    let count = read_u64(&mut cursor)?;
    if count > (bytes.len() as u64 / 17) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid document transaction journal entry count",
        ));
    }
    let mut changes = BTreeMap::new();
    for _ in 0..count {
        let collection = read_journal_string(&mut cursor)?;
        let id = read_journal_string(&mut cursor)?;
        let mut operation = [0];
        cursor.read_exact(&mut operation)?;
        let document = match operation[0] {
            0 => None,
            1 => Some(read_journal_string(&mut cursor)?),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid document transaction journal operation",
                ))
            }
        };
        DocumentStore::validate_record_part("collection", &collection)
            .and_then(|_| DocumentStore::validate_record_part("id", &id))
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if changes.insert((collection, id), document).is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "duplicate record in document transaction journal",
            ));
        }
    }
    if cursor.position() != bytes.len() as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "trailing bytes in document transaction journal",
        ));
    }
    Ok(changes)
}

fn read_u64(reader: &mut impl Read) -> io::Result<u64> {
    let mut bytes = [0; 8];
    reader.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

fn read_journal_string(reader: &mut Cursor<&[u8]>) -> io::Result<String> {
    let length = read_u64(reader)?;
    if length > MAX_JOURNAL_BYTES || length > reader.get_ref().len() as u64 - reader.position() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid string length in document transaction journal",
        ));
    }
    let length = usize::try_from(length).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "document transaction journal value is too large",
        )
    })?;
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes)?;
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

#[cfg(unix)]
fn sync_directory(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

#[cfg(not(unix))]
fn sync_directory(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn default_data_directory() -> io::Result<PathBuf> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "browser storage is provided by the Oxidact Web runtime",
    ))
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "android"))]
fn default_data_directory() -> io::Result<PathBuf> {
    std::env::var_os("OXIDACT_DATA_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "OXIDACT_DATA_DIR must point to the app-private Android files directory",
            )
        })
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "ios"))]
fn default_data_directory() -> io::Result<PathBuf> {
    home_directory().map(|home| {
        home.join("Library")
            .join("Application Support")
            .join("Oxidact")
    })
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "macos"))]
fn default_data_directory() -> io::Result<PathBuf> {
    home_directory().map(|home| {
        home.join("Library")
            .join("Application Support")
            .join("Oxidact")
    })
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "windows"))]
fn default_data_directory() -> io::Result<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|path| path.join("Oxidact"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA is not set"))
}

#[cfg(not(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_os = "macos",
    target_os = "windows"
)))]
fn default_data_directory() -> io::Result<PathBuf> {
    if let Some(path) = std::env::var_os("XDG_DATA_HOME") {
        return Ok(PathBuf::from(path).join("oxidact"));
    }
    home_directory().map(|home| home.join(".local").join("share").join("oxidact"))
}

#[cfg(any(
    target_os = "ios",
    target_os = "macos",
    all(
        not(target_arch = "wasm32"),
        not(any(
            target_os = "android",
            target_os = "ios",
            target_os = "macos",
            target_os = "windows"
        ))
    )
))]
fn home_directory() -> io::Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))
}

#[cfg(unix)]
fn set_private_directory_permissions(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn set_private_directory_permissions(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn set_private_file_permissions(options: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    options.mode(0o600);
}

#[cfg(not(unix))]
fn set_private_file_permissions(_: &mut OpenOptions) {}

fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(source, destination)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_directory() -> PathBuf {
        static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir().join(format!(
            "oxd-kv-test-{}-{}",
            std::process::id(),
            TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn documents_persist_and_collections_are_isolated() {
        let directory = test_directory();
        let mut store = DocumentStore::open(&directory).unwrap();
        store
            .put("../profile", "../name", "{\"name\":\"Oxidact\"}")
            .unwrap();
        store
            .put("../profile", "../name", "{\"name\":\"Updated\"}")
            .unwrap();
        store
            .put("other", "../name", "{\"name\":\"Other\"}")
            .unwrap();
        store
            .put("default", "1:ax", "{\"name\":\"Default\"}")
            .unwrap();
        store
            .put("a", "x", "{\"name\":\"Other collection\"}")
            .unwrap();

        let reopened = DocumentStore::open(&directory).unwrap();
        assert_eq!(
            reopened.get("../profile", "../name").unwrap().as_deref(),
            Some("{\"name\":\"Updated\"}")
        );
        assert_eq!(
            reopened.get("other", "../name").unwrap().as_deref(),
            Some("{\"name\":\"Other\"}")
        );
        assert_eq!(
            reopened.get("default", "1:ax").unwrap().as_deref(),
            Some("{\"name\":\"Default\"}")
        );
        assert_eq!(
            reopened.get("a", "x").unwrap().as_deref(),
            Some("{\"name\":\"Other collection\"}")
        );
        assert_eq!(reopened.get("other", "missing").unwrap(), None);
        assert_eq!(
            reopened.get("", "id").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn delete_reports_whether_a_document_existed() {
        let directory = test_directory();
        let mut store = DocumentStore::open(&directory).unwrap();
        store.put("users", "1", "{\"name\":\"A\"}").unwrap();
        assert!(store.delete("users", "1").unwrap());
        assert!(!store.delete("users", "1").unwrap());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn insert_and_update_preserve_crud_semantics() {
        let directory = test_directory();
        let mut store = DocumentStore::open(&directory).unwrap();
        assert!(store.insert("users", "1", "{\"name\":\"A\"}").unwrap());
        assert!(!store.insert("users", "1", "{\"name\":\"B\"}").unwrap());
        assert!(!store.update("users", "missing", "{}").unwrap());
        assert!(store.update("users", "1", "{\"name\":\"B\"}").unwrap());
        assert_eq!(
            store.get("users", "1").unwrap().as_deref(),
            Some("{\"name\":\"B\"}")
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn transactions_stage_reads_and_discard_changes_on_error() {
        let directory = test_directory();
        let store = DocumentStore::open(&directory).unwrap();
        store
            .transaction(|transaction| {
                assert!(transaction.insert("users", "1", "first")?);
                assert_eq!(transaction.get("users", "1")?.as_deref(), Some("first"));
                Ok(())
            })
            .unwrap();
        assert_eq!(store.get("users", "1").unwrap().as_deref(), Some("first"));

        let result = store.transaction(|transaction| {
            transaction.put("users", "1", "uncommitted")?;
            transaction.put("users", "2", "also uncommitted")?;
            Err::<(), _>(io::Error::other("abort"))
        });
        assert_eq!(result.unwrap_err().to_string(), "abort");
        assert_eq!(store.get("users", "1").unwrap().as_deref(), Some("first"));
        assert_eq!(store.get("users", "2").unwrap(), None);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn transaction_update_delete_and_insert_observe_prior_staged_changes() {
        let directory = test_directory();
        let mut store = DocumentStore::open(&directory).unwrap();
        store.put("users", "1", "old").unwrap();

        store
            .transaction(|transaction| {
                assert!(transaction.update("users", "1", "new")?);
                assert_eq!(transaction.get("users", "1")?.as_deref(), Some("new"));
                assert!(transaction.delete("users", "1")?);
                assert!(transaction.insert("users", "1", "recreated")?);
                assert_eq!(transaction.get("users", "1")?.as_deref(), Some("recreated"));
                Ok(())
            })
            .unwrap();

        assert_eq!(
            store.get("users", "1").unwrap().as_deref(),
            Some("recreated")
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn transaction_journal_replays_after_interrupted_commit() {
        let directory = test_directory();
        let store = DocumentStore::open(&directory).unwrap();
        let mut changes = BTreeMap::new();
        changes.insert(
            ("users".to_string(), "1".to_string()),
            Some("{\"name\":\"A\"}".to_string()),
        );
        changes.insert(
            ("users".to_string(), "2".to_string()),
            Some("{\"name\":\"B\"}".to_string()),
        );
        store.write_journal(&changes).unwrap();
        store
            .put_unlocked("users", "1", "{\"name\":\"A\"}")
            .unwrap();
        drop(store);

        let recovered = DocumentStore::open(&directory).unwrap();
        assert_eq!(
            recovered.get("users", "1").unwrap().as_deref(),
            Some("{\"name\":\"A\"}")
        );
        assert_eq!(
            recovered.get("users", "2").unwrap().as_deref(),
            Some("{\"name\":\"B\"}")
        );
        assert!(!directory.join(JOURNAL_NAME).exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn independent_store_handles_serialize_unique_inserts() {
        let directory = test_directory();
        let store = DocumentStore::open(&directory).unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
        let mut workers = Vec::new();
        for _ in 0..2 {
            let mut worker_store = store.clone();
            let worker_barrier = std::sync::Arc::clone(&barrier);
            workers.push(std::thread::spawn(move || {
                worker_barrier.wait();
                worker_store.insert("users", "same-id", "one").unwrap()
            }));
        }
        barrier.wait();
        let inserted = workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .filter(|inserted| *inserted)
            .count();

        assert_eq!(inserted, 1);
        fs::remove_dir_all(directory).unwrap();
    }
}
