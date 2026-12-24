//! Picks up theme files added, edited or removed while the launcher runs.

use std::time::{Duration, Instant};

use vertex_theme::ThemeCatalog;

pub(super) struct ThemeWatch {
    /// Fingerprint of the themes folder as of the catalog in use.
    signature: u64,
    last_check: Instant,
    /// Folder fingerprints computed off the UI thread, and whether one is being computed.
    scan: launcher_runtime::WorkerChannel<(u64, Option<ThemeCatalog>)>,
    scan_in_flight: bool,
}

impl ThemeWatch {
    const INTERVAL: Duration = Duration::from_secs(1);

    pub(super) fn new() -> Self {
        Self {
            signature: ThemeCatalog::directory_signature(),
            last_check: Instant::now(),
            scan: Default::default(),
            scan_in_flight: false,
        }
    }

    /// Looks at the folder at most once a second, on a worker; returns a catalog when the folder changed.
    pub(super) fn poll(&mut self) -> Option<ThemeCatalog> {
        if self.last_check.elapsed() < Self::INTERVAL {
            return None;
        }
        self.last_check = Instant::now();
        let changed = self.take_scan_result();
        if !self.scan_in_flight {
            self.start_scan();
        }
        changed
    }

    fn take_scan_result(&mut self) -> Option<ThemeCatalog> {
        let (signature, catalog) = self.scan.drain().items.into_iter().last()?;
        self.scan_in_flight = false;
        let catalog = catalog?;
        self.signature = signature;
        Some(catalog)
    }

    fn start_scan(&mut self) {
        self.scan_in_flight = true;
        let tx = self.scan.sender();
        let known = self.signature;
        launcher_runtime::spawn_blocking_detached(move || {
            let signature = ThemeCatalog::directory_signature();
            let catalog = (signature != known).then(ThemeCatalog::load);
            let _ = tx.send((signature, catalog));
        });
    }
}
