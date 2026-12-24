//! What has been saved or handed to the engine, so only real changes are written and a failed apply can be undone.

use std::sync::{Arc, Mutex};

use config::Config;
use instances::InstanceStore;

use super::saver::Saver;

/// The latest config and instances, written synchronously once the window closes so a background save that the exit
/// cut short cannot lose them.
pub(super) type ExitSnapshot = Arc<Mutex<Option<(Config, InstanceStore)>>>;

pub(super) struct Persistence {
    /// The config last handed to the engine appliers.
    submitted: Config,
    /// The config before that; a failed apply restores the failed domain's fields from it.
    before_submit: Config,
    saved_instances: InstanceStore,
    config_saver: Saver<Config>,
    store_saver: Saver<InstanceStore>,
    exit_snapshot: ExitSnapshot,
}

impl Persistence {
    pub(super) fn new(config: &Config, instances: &InstanceStore, exit_snapshot: ExitSnapshot) -> Self {
        Self {
            submitted: config.clone(),
            before_submit: config.clone(),
            saved_instances: instances.clone(),
            config_saver: Saver::new("settings", |config| {
                config::save_config(config).map_err(|err| err.to_string())
            }),
            store_saver: Saver::new("instances", |store| {
                instances::save_store(store).map_err(|err| err.to_string())
            }),
            exit_snapshot,
        }
    }

    pub(super) fn poll(&mut self) {
        self.config_saver.poll();
        self.store_saver.poll();
    }

    pub(super) fn submitted(&self) -> &Config {
        &self.submitted
    }

    /// The config from before the last submit.
    pub(super) fn previous(&self) -> &Config {
        &self.before_submit
    }

    pub(super) fn config_changed(&self, config: &Config) -> bool {
        *config != self.submitted
    }

    /// `config` was handed to the engine: save it and keep the one it replaced.
    pub(super) fn accept_config(&mut self, config: &Config) {
        self.config_saver.queue(config);
        self.before_submit = std::mem::replace(&mut self.submitted, config.clone());
    }

    /// `config` replaces the submitted one after a failed apply; the baseline before it is not moved.
    pub(super) fn reset_config(&mut self, config: &Config) {
        self.submitted = config.clone();
        self.config_saver.queue(config);
    }

    pub(super) fn instances_changed(&self, instances: &InstanceStore) -> bool {
        *instances != self.saved_instances
    }

    pub(super) fn accept_instances(&mut self, instances: &InstanceStore) {
        self.store_saver.queue(instances);
        self.saved_instances = instances.clone();
    }

    /// Keeps the exit snapshot equal to the current state, cloning only when it is stale.
    pub(super) fn publish_exit_snapshot(&self, config: &Config, instances: &InstanceStore) {
        let Ok(mut snapshot) = self.exit_snapshot.lock() else {
            return;
        };
        let stale = snapshot
            .as_ref()
            .is_none_or(|(saved_config, saved_store)| saved_config != config || saved_store != instances);
        if stale {
            *snapshot = Some((config.clone(), instances.clone()));
        }
    }
}
