use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct KvStore {
    directory: PathBuf,
}

impl KvStore {
    pub fn open(directory: impl AsRef<Path>) -> io::Result<Self> {
        let directory = directory.as_ref().to_path_buf();
        fs::create_dir_all(&directory)?;
        set_private_directory_permissions(&directory)?;
        Ok(Self { directory })
    }

    pub fn open_default() -> io::Result<Self> {
        Self::open(default_data_directory()?)
    }

    pub fn get(&self, key: &str) -> io::Result<Option<String>> {
        Self::validate_key(key)?;
        let path = self.key_path(key);
        match fs::read_to_string(path) {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn set(&mut self, key: &str, value: &str) -> io::Result<()> {
        Self::validate_key(key)?;
        let destination = self.key_path(key);
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary = self
            .directory
            .join(format!(".tmp-{}-{sequence}", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        set_private_file_permissions(&mut options);
        let mut file = options.open(&temporary)?;
        if let Err(error) = file
            .write_all(value.as_bytes())
            .and_then(|_| file.sync_all())
        {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        drop(file);
        if let Err(error) = replace_file(&temporary, &destination) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        Ok(())
    }

    pub fn remove(&mut self, key: &str) -> io::Result<bool> {
        Self::validate_key(key)?;
        match fs::remove_file(self.key_path(key)) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn validate_key(key: &str) -> io::Result<()> {
        if key.is_empty() {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "KV keys cannot be empty",
            ))
        } else {
            Ok(())
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    fn key_path(&self, key: &str) -> PathBuf {
        let mut encoded = String::with_capacity(key.len() * 2);
        for byte in key.as_bytes() {
            use std::fmt::Write as _;
            write!(&mut encoded, "{byte:02x}").expect("writing to a String cannot fail");
        }
        self.directory.join(encoded)
    }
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

#[cfg(windows)]
fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    if destination.exists() {
        fs::remove_file(destination)?;
    }
    fs::rename(source, destination)
}

#[cfg(not(windows))]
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
    fn values_persist_across_store_instances_and_keys_are_path_safe() {
        let directory = test_directory();
        let mut store = KvStore::open(&directory).unwrap();
        store.set("../profile/name", "Oxidact").unwrap();
        store.set("../profile/name", "Oxidact updated").unwrap();

        let reopened = KvStore::open(&directory).unwrap();
        assert_eq!(
            reopened.get("../profile/name").unwrap().as_deref(),
            Some("Oxidact updated")
        );
        assert_eq!(reopened.get("missing").unwrap(), None);
        assert_eq!(
            reopened.get("").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn remove_reports_whether_a_key_existed() {
        let directory = test_directory();
        let mut store = KvStore::open(&directory).unwrap();
        store.set("key", "value").unwrap();
        assert!(store.remove("key").unwrap());
        assert!(!store.remove("key").unwrap());
        fs::remove_dir_all(directory).unwrap();
    }
}
