use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub enum Boundary {
    NativeProbe = 0,
    ManagerConstruction = 1,
    RecoveryRead = 2,
    SystemProvider = 3,
    EndpointProbe = 4,
    ServiceStart = 5,
    ConfigMigration = 6,
    TrafficRead = 7,
    TrafficWrite = 8,
    TunnelPersistentConstruction = 9,
    Count = 10,
}

struct FixtureCounts {
    boundaries: [AtomicUsize; Boundary::Count as usize],
    constructions: AtomicUsize,
}

/// Owned by one UI fixture and cloned into every service or async task whose
/// attempted side effects need to be attributed to that fixture.
struct FixtureState {
    counts: Arc<FixtureCounts>,
    device_io: tunnel_gateway::test_guard::DeviceIoGuard,
    certificate_source_reads: AtomicUsize,
    certificate_default_path_resolutions: AtomicUsize,
    certificate_real_io: AtomicUsize,
    certificate_export_blocked: AtomicUsize,
    certificate_export_path_resolutions: AtomicUsize,
    certificate_export_reads: AtomicUsize,
    certificate_export_writes: AtomicUsize,
}

#[derive(Clone)]
pub struct UiFixtureContext(Arc<FixtureState>);

impl UiFixtureContext {
    pub fn new() -> Self {
        Self(Arc::new(FixtureState {
            counts: Arc::new(FixtureCounts {
                boundaries: [const { AtomicUsize::new(0) }; Boundary::Count as usize],
                constructions: AtomicUsize::new(0),
            }),
            device_io: tunnel_gateway::test_guard::DeviceIoGuard::blocking(),
            certificate_source_reads: AtomicUsize::new(0),
            certificate_default_path_resolutions: AtomicUsize::new(0),
            certificate_real_io: AtomicUsize::new(0),
            certificate_export_blocked: AtomicUsize::new(0),
            certificate_export_path_resolutions: AtomicUsize::new(0),
            certificate_export_reads: AtomicUsize::new(0),
            certificate_export_writes: AtomicUsize::new(0),
        }))
    }

    pub fn with_test_device_directory(
        directory: tunnel_gateway::test_guard::TestDeviceDataDir,
    ) -> Self {
        let mut context = Self::new();
        Arc::get_mut(&mut context.0)
            .expect("new context is unique")
            .device_io =
            tunnel_gateway::test_guard::DeviceIoGuard::allowing_test_directory(directory);
        context
    }

    pub fn with_test_device_directory_and_memory_gateway(
        directory: tunnel_gateway::test_guard::TestDeviceDataDir,
        gateway: tunnel_gateway::test_guard::TestGatewayIo,
    ) -> Self {
        Self(Arc::new(FixtureState {
            counts: Arc::new(FixtureCounts {
                boundaries: [const { AtomicUsize::new(0) }; Boundary::Count as usize],
                constructions: AtomicUsize::new(0),
            }),
            device_io: tunnel_gateway::test_guard::DeviceIoGuard::allowing_test_directory_with_memory_gateway(
                directory,
                gateway,
            ),
            certificate_source_reads: AtomicUsize::new(0),
            certificate_default_path_resolutions: AtomicUsize::new(0),
            certificate_real_io: AtomicUsize::new(0),
            certificate_export_blocked: AtomicUsize::new(0),
            certificate_export_path_resolutions: AtomicUsize::new(0),
            certificate_export_reads: AtomicUsize::new(0),
            certificate_export_writes: AtomicUsize::new(0),
        }))
    }

    pub fn record_construction(&self) {
        self.0.counts.constructions.fetch_add(1, Ordering::SeqCst);
    }

    /// Record a blocked boundary on this fixture only.
    pub fn block(&self, boundary: Boundary) {
        self.0.counts.boundaries[boundary as usize].fetch_add(1, Ordering::SeqCst);
    }

    pub fn counts(&self) -> ([usize; Boundary::Count as usize], usize) {
        (
            std::array::from_fn(|index| self.0.counts.boundaries[index].load(Ordering::SeqCst)),
            self.0.counts.constructions.load(Ordering::SeqCst),
        )
    }

    pub fn device_io_guard(&self) -> tunnel_gateway::test_guard::DeviceIoGuard {
        self.0.device_io.clone()
    }

    pub fn test_device_directory(&self) -> Option<tunnel_gateway::test_guard::TestDeviceDataDir> {
        self.0.device_io.test_device_directory()
    }

    pub fn device_io_counts(&self) -> [usize; 3] {
        self.0.device_io.counts()
    }

    pub fn device_certificate_source(&self) -> Option<Arc<[u8]>> {
        self.0
            .certificate_source_reads
            .fetch_add(1, Ordering::SeqCst);
        None
    }

    pub fn record_device_certificate_default_path_resolution(&self) {
        self.0
            .certificate_default_path_resolutions
            .fetch_add(1, Ordering::SeqCst);
    }

    pub fn record_device_certificate_real_io(&self) {
        self.0.certificate_real_io.fetch_add(1, Ordering::SeqCst);
    }

    pub fn device_certificate_counts(&self) -> [usize; 3] {
        [
            self.0.certificate_source_reads.load(Ordering::SeqCst),
            self.0
                .certificate_default_path_resolutions
                .load(Ordering::SeqCst),
            self.0.certificate_real_io.load(Ordering::SeqCst),
        ]
    }

    pub fn record_device_certificate_export_blocked(&self) {
        self.0
            .certificate_export_blocked
            .fetch_add(1, Ordering::SeqCst);
    }

    pub fn device_certificate_export_blocked(&self) -> usize {
        self.0.certificate_export_blocked.load(Ordering::SeqCst)
    }

    pub fn record_certificate_export_path_resolution(&self) {
        self.0
            .certificate_export_path_resolutions
            .fetch_add(1, Ordering::SeqCst);
    }

    pub fn record_certificate_export_read(&self) {
        self.0
            .certificate_export_reads
            .fetch_add(1, Ordering::SeqCst);
    }

    pub fn record_certificate_export_write(&self) {
        self.0
            .certificate_export_writes
            .fetch_add(1, Ordering::SeqCst);
    }

    pub fn certificate_export_io_counts(&self) -> [usize; 3] {
        [
            self.0
                .certificate_export_path_resolutions
                .load(Ordering::SeqCst),
            self.0.certificate_export_reads.load(Ordering::SeqCst),
            self.0.certificate_export_writes.load(Ordering::SeqCst),
        ]
    }
}

impl Default for UiFixtureContext {
    fn default() -> Self {
        Self::new()
    }
}
