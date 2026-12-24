//! Background saving: at most one write in flight, and the newest queued state wins.

use launcher_ui::notification;

/// Background saves of the config and instance store: at most one write in flight, the newest state wins.
pub(super) struct Saver<T: Clone + Send + 'static> {
    pending: Option<T>,
    in_flight: bool,
    results: launcher_runtime::WorkerChannel<Result<(), String>>,
    what: &'static str,
    save: fn(&T) -> Result<(), String>,
}

impl<T: Clone + Send + 'static> Saver<T> {
    pub(super) fn new(what: &'static str, save: fn(&T) -> Result<(), String>) -> Self {
        Self {
            pending: None,
            in_flight: false,
            results: Default::default(),
            what,
            save,
        }
    }

    pub(super) fn queue(&mut self, value: &T) {
        self.pending = Some(value.clone());
        self.start();
    }

    fn start(&mut self) {
        if self.in_flight {
            return;
        }
        let Some(value) = self.pending.take() else {
            return;
        };
        let tx = self.results.sender();
        let save = self.save;
        self.in_flight = true;
        launcher_runtime::spawn_blocking_detached(move || {
            let _ = tx.send(save(&value));
        });
    }

    pub(super) fn poll(&mut self) {
        let drained = self.results.drain();
        if drained.disconnected {
            self.in_flight = false;
        }
        for result in drained.items {
            self.in_flight = false;
            if let Err(err) = result {
                tracing::error!(target: "vertexlauncher/se5/save", "Failed to save {}: {err}", self.what);
                notification::error!("save", "Failed to save {what}: {err}", what = self.what, err = err);
            }
        }
        self.start();
    }

}
