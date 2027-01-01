use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct DocumentStore {
    directory: PathBuf,
}

impl DocumentStore {
    pub fn open(directory: impl AsRef<Path>) -> io::Result<Self> {
        let directory = directory.as_ref().to_path_buf();
        fs::create_dir_all(&directory)?;
        set_private_directory_permissions(&directory)?;
        Ok(Self { directory })
    }

    pub fn open_default() -> io::Result<Self> {
        Self::open(default_data_directory()?)
    }

    pub fn get(&self, collection: &str, id: &str) -> io::Result<Option<String>> {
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
        Self::validate_record_part("collection", collection)?;
        Self::validate_record_part("id", id)?;
        match fs::metadata(self.record_path(collection, id)) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        }
        self.put(collection, id, document)?;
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
        Self::validate_record_part("collection", collection)?;
        Self::validate_record_part("id", id)?;
        match fs::remove_file(self.record_path(collection, id)) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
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

fn encode_record_part(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len() * 2);
    for byte in value.bytes() {
        use std::fmt::Write as _;
        write!(&mut encoded, "{byte:02x}").expect("writing to a String cannot fail");
    }
    encoded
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
}
