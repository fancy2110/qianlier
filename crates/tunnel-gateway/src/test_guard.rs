use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
};
use tokio::{io::DuplexStream, sync::mpsc};

static NEXT_TEST_DIRECTORY: AtomicUsize = AtomicUsize::new(1);

#[cfg(unix)]
type OwnedFileIdentity = (u64, u64);
#[cfg(windows)]
type OwnedFileIdentity = (u32, u64);

#[cfg(unix)]
fn unlink_owned_file(
    directory: &std::fs::File,
    name: &str,
    expected: OwnedFileIdentity,
) -> std::io::Result<()> {
    let metadata = rustix::fs::statat(directory, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW)
        .map_err(std::io::Error::from)?;
    if (metadata.st_dev as u64, metadata.st_ino as u64) != expected {
        return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
    }
    rustix::fs::unlinkat(directory, name, rustix::fs::AtFlags::empty())
        .map_err(std::io::Error::from)
}

fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

#[cfg(windows)]
fn open_windows_directory(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1 | 0x2) // FILE_SHARE_READ | FILE_SHARE_WRITE, excluding delete/rename
        .custom_flags(0x0200_0000 | 0x0020_0000) // BACKUP_SEMANTICS | OPEN_REPARSE_POINT
        .open(path)?;
    if file.metadata()?.file_attributes() & (0x400 | 0x10) != 0x10 {
        return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
    }
    Ok(file)
}

#[cfg(windows)]
fn windows_file_identity(file: &std::fs::File) -> std::io::Result<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    let mut info = windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `file` owns a live Windows handle, and `info` is a valid writable output buffer.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetFileInformationByHandle(
            file.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE,
            &mut info,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok((
        info.dwVolumeSerialNumber,
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}

#[cfg(windows)]
fn open_windows_file(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let file = std::fs::OpenOptions::new()
        .read(true)
        .access_mode(0x8000_0000 | 0x0001_0000) // GENERIC_READ | DELETE
        .share_mode(0x1 | 0x2)
        .custom_flags(0x0020_0000) // FILE_FLAG_OPEN_REPARSE_POINT
        .open(path)?;
    if file.metadata()?.file_attributes() & (0x400 | 0x10) != 0 {
        return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
    }
    Ok(file)
}

#[cfg(windows)]
fn delete_windows_file(file: &std::fs::File) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    let disposition =
        windows_sys::Win32::Storage::FileSystem::FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: `file` is a live handle opened with DELETE access and `disposition` is valid.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::SetFileInformationByHandle(
            file.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE,
            windows_sys::Win32::Storage::FileSystem::FileDispositionInfo,
            (&disposition as *const windows_sys::Win32::Storage::FileSystem::FILE_DISPOSITION_INFO)
                .cast(),
            std::mem::size_of_val(&disposition) as u32,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
fn rename_windows_registry(file: &std::fs::File, directory: &std::fs::File) -> std::io::Result<()> {
    use std::mem::{offset_of, size_of_val};
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Wdk::Storage::FileSystem::{
        FILE_RENAME_INFORMATION, FILE_RENAME_INFORMATION_0, FileRenameInformation,
        NtSetInformationFile,
    };
    use windows_sys::Win32::Foundation::{HANDLE, RtlNtStatusToDosError};
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

    // FILE_RENAME_INFORMATION with its trailing WCHAR array sized for the fixed leaf.
    #[repr(C)]
    struct RegistryRename {
        options: FILE_RENAME_INFORMATION_0,
        root_directory: HANDLE,
        file_name_length: u32,
        file_name: [u16; 12],
    }
    const {
        assert!(
            offset_of!(RegistryRename, file_name) == offset_of!(FILE_RENAME_INFORMATION, FileName)
        );
    }
    let file_name = b"devices.json".map(u16::from);
    let info = RegistryRename {
        options: FILE_RENAME_INFORMATION_0 {
            ReplaceIfExists: true,
        },
        root_directory: directory.as_raw_handle(),
        file_name_length: size_of_val(&file_name) as u32,
        file_name,
    };
    let mut io_status = IO_STATUS_BLOCK::default();
    // SetFileInformationByHandle can expand the leaf against the process CWD while
    // retaining RootDirectory, an invalid pair. Pass the relative name directly to NT.
    // SAFETY: Both handles stay open. The source is synchronous with DELETE access,
    // and the counted name and writable status block live through the call.
    let status = unsafe {
        NtSetInformationFile(
            file.as_raw_handle(),
            &mut io_status,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
            FileRenameInformation,
        )
    };
    if status < 0 {
        // SAFETY: The conversion accepts the NTSTATUS returned by NtSetInformationFile.
        let code = unsafe { RtlNtStatusToDosError(status) };
        return Err(std::io::Error::from_raw_os_error(code as i32));
    }
    Ok(())
}

#[derive(Debug)]
struct TestDirectoryInner {
    path: PathBuf,
    workspace: PathBuf,
    target_root: PathBuf,
    directory: std::fs::File,
    #[cfg(windows)]
    _target_directory: Arc<std::fs::File>,
    owned_files: Mutex<HashMap<String, OwnedFileIdentity>>,
    #[cfg(unix)]
    identity: (u64, u64),
    #[cfg(windows)]
    identity: (u32, u64),
}

impl Drop for TestDirectoryInner {
    fn drop(&mut self) {
        let owned_files = self
            .owned_files
            .get_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        for (name, identity) in owned_files {
            #[cfg(unix)]
            let _ = identity;
            #[cfg(unix)]
            let result = unlink_owned_file(&self.directory, name.as_str(), identity);
            #[cfg(windows)]
            let result = (|| {
                let current_identity = open_windows_directory(&self.path)
                    .and_then(|file| windows_file_identity(&file));
                if !matches!(current_identity, Ok(identity) if identity == self.identity) {
                    Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
                } else {
                    let path = self.path.join(name);
                    let file = open_windows_file(&path)?;
                    if windows_file_identity(&file)? != identity {
                        return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
                    }
                    delete_windows_file(&file)
                }
            })();
            if let Err(error) = result {
                if error.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(target: "qianli_tunnel", kind = ?error, "test device fixture file cleanup failed");
                }
            }
        }
    }
}

/// A disposable device registry directory created and owned by one test fixture.
#[derive(Clone, Debug)]
pub struct TestDeviceDataDir(Arc<TestDirectoryInner>);

impl TestDeviceDataDir {
    pub fn create() -> std::io::Result<Self> {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).canonicalize()?;
        let workspace = manifest.parent().and_then(Path::parent).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "gateway workspace root missing",
            )
        })?;
        let target_parent = workspace.join("target");
        let target_metadata = std::fs::symlink_metadata(&target_parent)?;
        if !target_metadata.is_dir() || is_reparse_point(&target_metadata) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "workspace target must be a real directory",
            ));
        }
        let target = target_parent.join("ui-device-fixtures");
        match std::fs::create_dir(&target) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let metadata = std::fs::symlink_metadata(&target)?;
        if !metadata.is_dir() || is_reparse_point(&metadata) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "test device fixture root must not be a symlink",
            ));
        }
        let target = target.canonicalize()?;
        #[cfg(windows)]
        let target_directory = Arc::new(open_windows_directory(&target)?);
        for attempt in 0..32 {
            let sequence = NEXT_TEST_DIRECTORY.fetch_add(1, Ordering::Relaxed);
            let path = target.join(format!("fixture-{}-{sequence}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => {
                    #[cfg(unix)]
                    let identity = {
                        use std::os::unix::fs::MetadataExt;
                        let metadata = std::fs::symlink_metadata(&path)?;
                        (metadata.dev(), metadata.ino())
                    };
                    #[cfg(unix)]
                    let directory = std::fs::File::open(&path)?;
                    #[cfg(windows)]
                    let directory = open_windows_directory(&path)?;
                    #[cfg(windows)]
                    let identity = windows_file_identity(&directory)?;
                    return Ok(Self(Arc::new(TestDirectoryInner {
                        path,
                        workspace: workspace.to_owned(),
                        target_root: target,
                        directory,
                        #[cfg(windows)]
                        _target_directory: target_directory.clone(),
                        owned_files: Mutex::new(HashMap::new()),
                        #[cfg(unix)]
                        identity,
                        #[cfg(windows)]
                        identity,
                    })));
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt < 31 => {
                }
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "could not allocate test device directory",
        ))
    }

    pub fn path(&self) -> &Path {
        &self.0.path
    }

    fn is_safe_device_path(&self, directory: &Path) -> bool {
        if directory != self.path() {
            return false;
        }
        let Ok(root_metadata) = std::fs::symlink_metadata(&self.0.target_root) else {
            return false;
        };
        let Ok(target_metadata) = std::fs::symlink_metadata(self.0.workspace.join("target")) else {
            return false;
        };
        let Ok(metadata) = std::fs::symlink_metadata(directory) else {
            return false;
        };
        let identity_matches = {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                metadata.dev() == self.0.identity.0 && metadata.ino() == self.0.identity.1
            }
            #[cfg(windows)]
            {
                matches!(
                    open_windows_directory(directory)
                        .and_then(|candidate| windows_file_identity(&candidate)),
                    Ok(identity) if identity == self.0.identity
                )
            }
        };
        root_metadata.is_dir()
            && !is_reparse_point(&root_metadata)
            && target_metadata.is_dir()
            && !is_reparse_point(&target_metadata)
            && metadata.is_dir()
            && !is_reparse_point(&metadata)
            && identity_matches
    }

    fn open_registry(&self, directory: &Path) -> std::io::Result<std::fs::File> {
        if !self.is_safe_device_path(directory) {
            return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        }
        #[cfg(unix)]
        let file = {
            let fd = rustix::fs::openat(
                &self.0.directory,
                "devices.json",
                rustix::fs::OFlags::RDONLY
                    | rustix::fs::OFlags::NOFOLLOW
                    | rustix::fs::OFlags::CLOEXEC,
                rustix::fs::Mode::empty(),
            )
            .map_err(std::io::Error::from)?;
            std::fs::File::from(fd)
        };
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
            let file = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(0x0020_0000) // FILE_FLAG_OPEN_REPARSE_POINT
                .open(directory.join("devices.json"))?;
            if file.metadata()?.file_attributes() & (0x400 | 0x10) != 0 {
                return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
            }
            file
        };
        Ok(file)
    }

    fn replace_registry(&self, directory: &Path, contents: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        static NEXT_TEMP: AtomicUsize = AtomicUsize::new(1);
        if !self.is_safe_device_path(directory) {
            return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        }
        let temporary = format!(
            ".devices-{}-{}.tmp",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        );
        #[cfg(unix)]
        let mut file = {
            let fd = rustix::fs::openat(
                &self.0.directory,
                &temporary,
                rustix::fs::OFlags::WRONLY
                    | rustix::fs::OFlags::CREATE
                    | rustix::fs::OFlags::EXCL
                    | rustix::fs::OFlags::NOFOLLOW
                    | rustix::fs::OFlags::CLOEXEC,
                rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
            )
            .map_err(std::io::Error::from)?;
            std::fs::File::from(fd)
        };
        #[cfg(windows)]
        let mut file = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .access_mode(0x4000_0000 | 0x0001_0000) // GENERIC_WRITE | DELETE
                .share_mode(0x1 | 0x2)
                .custom_flags(0x0020_0000) // FILE_FLAG_OPEN_REPARSE_POINT
                .open(directory.join(&temporary))?
        };
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            let metadata = file.metadata()?;
            (metadata.dev(), metadata.ino())
        };
        #[cfg(windows)]
        let identity = windows_file_identity(&file)?;
        self.0
            .owned_files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(temporary.clone(), identity);
        let result = (|| {
            file.write_all(contents)?;
            file.sync_all()?;
            #[cfg(unix)]
            rustix::fs::renameat(
                &self.0.directory,
                &temporary,
                &self.0.directory,
                "devices.json",
            )
            .map_err(std::io::Error::from)?;
            #[cfg(windows)]
            {
                rename_windows_registry(&file, &self.0.directory)?;
            }
            let mut owned = self
                .0
                .owned_files
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            owned.remove(&temporary);
            owned.insert("devices.json".to_owned(), identity);
            #[cfg(unix)]
            self.0.directory.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            #[cfg(unix)]
            let _ = unlink_owned_file(&self.0.directory, &temporary, identity);
        }
        result
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::{TestDeviceDataDir, windows_file_identity};
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn replacement_is_atomic_when_destination_is_locked_and_succeeds_after_release() {
        let directory = TestDeviceDataDir::create().expect("owned test directory");
        directory
            .replace_registry(directory.path(), b"old-registry")
            .expect("initial registry write");

        let fixture_path = directory.path().to_owned();
        let registry = fixture_path.join("devices.json");
        let locked_destination = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2)
            .custom_flags(0x0020_0000)
            .open(&registry)
            .expect("hold existing registry without delete sharing");
        let original_id = windows_file_identity(&locked_destination).expect("original identity");
        let error = directory
            .replace_registry(directory.path(), b"new-registry")
            .expect_err("locked destination prevents replacement");
        assert_ne!(error.kind(), std::io::ErrorKind::InvalidInput);
        drop(locked_destination);

        let mut old = directory
            .open_registry(directory.path())
            .expect("old registry remains openable");
        assert_eq!(
            windows_file_identity(&old).expect("old identity"),
            original_id
        );
        let mut contents = Vec::new();
        old.read_to_end(&mut contents).expect("read old registry");
        assert_eq!(contents, b"old-registry");
        drop(old);

        directory
            .replace_registry(directory.path(), b"new-registry")
            .expect("atomic replacement after releasing the lock");
        let mut current = directory
            .open_registry(directory.path())
            .expect("replacement registry reopens");
        assert_ne!(
            windows_file_identity(&current).expect("new identity"),
            original_id
        );
        contents.clear();
        current
            .read_to_end(&mut contents)
            .expect("read replacement registry");
        assert_eq!(contents, b"new-registry");
        drop(current);

        let sentinel = directory.path().join("external-sentinel");
        std::fs::write(&sentinel, b"preserve-me").expect("create external sentinel");
        let replaced_registry = directory.path().join("registry-owned-file");
        std::fs::rename(&registry, &replaced_registry).expect("move owned registry aside");
        std::fs::write(&registry, b"external-registry-sentinel")
            .expect("place external registry sentinel");
        let moved = directory.path().with_extension("moved");
        assert!(std::fs::rename(directory.path(), &moved).is_err());
        drop(directory);
        for entry in std::fs::read_dir(fixture_path).expect("inspect fixture cleanup") {
            let name = entry.expect("read fixture entry").file_name();
            assert!(!name.to_string_lossy().starts_with(".devices-"), "{name:?}");
        }
        assert_eq!(
            std::fs::read(sentinel).expect("sentinel remains"),
            b"preserve-me"
        );
        assert_eq!(
            std::fs::read(registry).expect("replacement registry sentinel remains"),
            b"external-registry-sentinel"
        );
    }
}

#[cfg(all(test, unix))]
mod unix_drop_tests {
    use super::TestDeviceDataDir;

    #[test]
    fn drop_preserves_same_name_replacement_and_failed_temp_cleanup_is_scoped() {
        let directory = TestDeviceDataDir::create().expect("owned test directory");
        directory
            .replace_registry(directory.path(), b"owned-registry")
            .expect("initial registry write");
        let registry = directory.path().join("devices.json");
        let saved = directory.path().join("moved-owned-registry");
        std::fs::rename(&registry, &saved).expect("move owned registry aside");
        std::fs::write(&registry, b"external-sentinel").expect("install same-name sentinel");
        drop(directory);
        assert_eq!(std::fs::read(&registry).unwrap(), b"external-sentinel");
        std::fs::remove_file(saved).unwrap();

        let failed = TestDeviceDataDir::create().expect("second owned test directory");
        std::fs::create_dir(failed.path().join("devices.json")).unwrap();
        assert!(
            failed
                .replace_registry(failed.path(), b"will-fail")
                .is_err()
        );
        let leftovers = std::fs::read_dir(failed.path())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .filter(|name| name.to_string_lossy().starts_with(".devices-"))
            .count();
        assert_eq!(leftovers, 0);
    }
}

#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub enum Boundary {
    DeviceLoad = 0,
    DevicePersist = 1,
    ListenerBind = 2,
}

#[derive(Debug)]
struct Counts([AtomicUsize; 3]);

/// Cloneable guard owned by one UI fixture and shared with gateway async work.
#[derive(Clone, Debug)]
pub struct DeviceIoGuard {
    blocked: [bool; 3],
    counts: Arc<Counts>,
    test_directory: Option<TestDeviceDataDir>,
    memory_gateway: Option<TestGatewayIo>,
}

impl DeviceIoGuard {
    pub fn blocking() -> Self {
        Self {
            blocked: [true; 3],
            counts: Arc::new(Counts([const { AtomicUsize::new(0) }; 3])),
            test_directory: None,
            memory_gateway: None,
        }
    }

    pub fn allowing_test_directory(test_directory: TestDeviceDataDir) -> Self {
        Self {
            blocked: [false, false, true],
            counts: Arc::new(Counts([const { AtomicUsize::new(0) }; 3])),
            test_directory: Some(test_directory),
            memory_gateway: None,
        }
    }

    pub fn allowing_test_directory_with_memory_gateway(
        test_directory: TestDeviceDataDir,
        memory_gateway: TestGatewayIo,
    ) -> Self {
        Self {
            blocked: [false, false, false],
            counts: Arc::new(Counts([const { AtomicUsize::new(0) }; 3])),
            test_directory: Some(test_directory),
            memory_gateway: Some(memory_gateway),
        }
    }

    /// Return true only after recording a rejected side effect.
    pub fn block(&self, boundary: Boundary) -> bool {
        if self.blocked[boundary as usize] {
            self.counts.0[boundary as usize].fetch_add(1, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    pub fn counts(&self) -> [usize; 3] {
        std::array::from_fn(|index| self.counts.0[index].load(Ordering::SeqCst))
    }

    pub fn test_device_directory(&self) -> Option<TestDeviceDataDir> {
        self.test_directory.clone()
    }

    pub fn memory_gateway(&self) -> Option<TestGatewayIo> {
        self.memory_gateway.clone()
    }

    pub fn read_test_device_registry(
        &self,
        directory: &Path,
    ) -> Option<std::io::Result<std::fs::File>> {
        self.test_directory
            .as_ref()
            .map(|owned| owned.open_registry(directory))
    }

    pub fn replace_test_device_registry(
        &self,
        directory: &Path,
        contents: &[u8],
    ) -> Option<std::io::Result<()>> {
        self.test_directory
            .as_ref()
            .map(|owned| owned.replace_registry(directory, contents))
    }

    pub fn block_device_path(&self, boundary: Boundary, directory: &Path) -> bool {
        let file = directory.join("devices.json");
        let unsafe_path = self
            .test_directory
            .as_ref()
            .map_or(true, |owned| !owned.is_safe_device_path(directory))
            || match std::fs::symlink_metadata(&file) {
                Ok(metadata) => metadata.file_type().is_symlink(),
                Err(error) => error.kind() != std::io::ErrorKind::NotFound,
            };
        if self.blocked[boundary as usize] || unsafe_path {
            self.counts.0[boundary as usize].fetch_add(1, Ordering::SeqCst);
            true
        } else {
            false
        }
    }
}

#[derive(Default)]
struct GatewayState {
    occupied: HashSet<SocketAddr>,
    listeners: HashMap<SocketAddr, (u64, mpsc::Sender<(DuplexStream, SocketAddr)>)>,
    next_id: u64,
    bind_attempts: usize,
    accepted_connections: usize,
}

/// Per-fixture listener and transport used by the device UI integration test.
/// No OS socket or host configuration is touched by this implementation.
#[derive(Clone, Default)]
pub struct TestGatewayIo(Arc<Mutex<GatewayState>>);

impl std::fmt::Debug for TestGatewayIo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestGatewayIo")
            .field("active_listeners", &self.active_listeners())
            .finish()
    }
}

impl TestGatewayIo {
    pub fn occupy(&self, address: SocketAddr) -> std::io::Result<TestOccupiedAddress> {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if state.listeners.contains_key(&address) || !state.occupied.insert(address) {
            return Err(std::io::Error::from(std::io::ErrorKind::AddrInUse));
        }
        Ok(TestOccupiedAddress {
            gateway: self.clone(),
            address,
        })
    }

    pub fn bind(&self, address: SocketAddr) -> std::io::Result<TestGatewayListener> {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.bind_attempts += 1;
        if state.occupied.contains(&address) || state.listeners.contains_key(&address) {
            return Err(std::io::Error::from(std::io::ErrorKind::AddrInUse));
        }
        let (sender, receiver) = mpsc::channel(8);
        state.next_id += 1;
        let id = state.next_id;
        state.listeners.insert(address, (id, sender));
        Ok(TestGatewayListener {
            gateway: self.clone(),
            address,
            id,
            receiver,
        })
    }

    pub async fn connect(&self, address: SocketAddr) -> std::io::Result<DuplexStream> {
        let sender = self
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .listeners
            .get(&address)
            .map(|(_, sender)| sender.clone())
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::ConnectionRefused))?;
        let (client, server) = tokio::io::duplex(64 * 1024);
        sender
            .send((server, address))
            .await
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::ConnectionRefused))?;
        Ok(client)
    }

    pub fn active_listeners(&self) -> usize {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .listeners
            .len()
    }

    pub fn bind_attempts(&self) -> usize {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .bind_attempts
    }

    pub fn accepted_connections(&self) -> usize {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .accepted_connections
    }
}

pub struct TestOccupiedAddress {
    gateway: TestGatewayIo,
    address: SocketAddr,
}

impl Drop for TestOccupiedAddress {
    fn drop(&mut self) {
        self.gateway
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .occupied
            .remove(&self.address);
    }
}

pub struct TestGatewayListener {
    gateway: TestGatewayIo,
    address: SocketAddr,
    id: u64,
    receiver: mpsc::Receiver<(DuplexStream, SocketAddr)>,
}

impl TestGatewayListener {
    pub async fn accept(&mut self) -> std::io::Result<(DuplexStream, SocketAddr)> {
        let accepted = self
            .receiver
            .recv()
            .await
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::ConnectionAborted))?;
        self.gateway
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .accepted_connections += 1;
        Ok(accepted)
    }
}

impl Drop for TestGatewayListener {
    fn drop(&mut self) {
        let mut state = self
            .gateway
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if state
            .listeners
            .get(&self.address)
            .is_some_and(|(id, _)| *id == self.id)
        {
            state.listeners.remove(&self.address);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TestGatewayIo;
    use std::{
        net::SocketAddr,
        sync::{Arc, Barrier},
    };

    #[test]
    fn memory_gateway_instances_isolate_occupied_bind_retry_and_release() {
        let first = TestGatewayIo::default();
        let second = TestGatewayIo::default();
        let address: SocketAddr = "127.0.0.1:19843".parse().unwrap();
        let occupied = first.occupy(address).unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let (first_result, second_result) = std::thread::scope(|scope| {
            let barrier_a = barrier.clone();
            let first = first.clone();
            let a = scope.spawn(move || {
                barrier_a.wait();
                first.bind(address).is_err()
            });
            let barrier_b = barrier.clone();
            let second = second.clone();
            let b = scope.spawn(move || {
                barrier_b.wait();
                second
                    .bind(address)
                    .expect("separate fixture bind succeeds")
            });
            (a.join().unwrap(), b.join().unwrap())
        });
        assert!(first_result);
        assert_eq!(first.active_listeners(), 0);
        assert_eq!(second.active_listeners(), 1);
        assert_eq!(first.bind_attempts(), 1);
        assert_eq!(second.bind_attempts(), 1);
        drop(occupied);
        let first_listener = first.bind(address).expect("released fixture retries");
        assert_eq!(first.active_listeners(), 1);
        assert_eq!(first.bind_attempts(), 2);
        drop(first_listener);
        drop(second_result);
        assert_eq!(first.active_listeners(), 0);
        assert_eq!(second.active_listeners(), 0);
    }
}
