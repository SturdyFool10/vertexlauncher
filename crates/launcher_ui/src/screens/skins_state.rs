use vertex_i18n::tr;
use super::*;

#[derive(Clone)]
pub(super) struct SkinManagerState {
    pub(super) active_profile_id: Option<String>,
    pub(super) active_player_name: Option<String>,
    pub(super) access_token: Option<String>,
    pub(super) base_skin_png: Option<Vec<u8>>,
    pub(super) pending_skin_png: Option<Vec<u8>>,
    pub(super) pending_skin_path: Option<PathBuf>,
    pub(super) initial_variant: MinecraftSkinVariant,
    pub(super) pending_variant: MinecraftSkinVariant,
    pub(super) available_capes: Vec<CapeChoice>,
    pub(super) initial_cape_id: Option<String>,
    pub(super) pending_cape_id: Option<String>,
    pub(super) show_elytra: bool,
    pub(super) status_message: Option<String>,
    pub(super) save_in_progress: bool,
    pub(super) refresh_in_progress: bool,
    pub(super) worker_rx: Option<Arc<Mutex<Receiver<WorkerEvent>>>>,
    /// The cached account being read on a worker (it may touch the OS keyring), for the profile named first.
    pub(super) snapshot_rx:
        Option<Arc<Mutex<Receiver<(String, Result<auth::CachedAccountsState, String>)>>>>,
    pub(super) pick_skin_in_progress: bool,
    pub(super) pick_skin_results_rx:
        Option<Arc<Mutex<Receiver<Result<(PathBuf, Vec<u8>), String>>>>>,
    pub(super) preview_msaa_samples: u32,
    pub(super) preview_aa_mode: SkinPreviewAaMode,
    pub(super) last_preview_aa_mode: SkinPreviewAaMode,
    pub(super) preview_texel_aa_mode: SkinPreviewTexelAaMode,
    pub(super) last_preview_texel_aa_mode: SkinPreviewTexelAaMode,
    pub(super) preview_motion_blur_enabled: bool,
    pub(super) last_preview_motion_blur_enabled: bool,
    pub(super) preview_motion_blur_amount: f32,
    pub(super) last_preview_motion_blur_amount: f32,
    pub(super) preview_motion_blur_shutter_frames: f32,
    pub(super) last_preview_motion_blur_shutter_frames: f32,
    pub(super) preview_motion_blur_sample_count: usize,
    pub(super) last_preview_motion_blur_sample_count: usize,
    pub(super) preview_3d_layers_enabled: bool,
    pub(super) last_preview_3d_layers_enabled: bool,
    pub(super) expressions_enabled: bool,
    pub(super) last_expressions_enabled: bool,
    pub(super) cached_expression_layout_hash: Option<u64>,
    pub(super) cached_expression_layout: Option<DetectedExpressionsLayout>,
    pub(super) preview_motion_mode: PreviewMotionMode,
    pub(super) preview_motion_blend: f32,
    pub(super) preview_limb_swing: f32,
    pub(super) skin_texture_hash: Option<u64>,
    pub(super) skin_sample: Option<Arc<RgbaImage>>,
    pub(super) cape_texture_hash: Option<u64>,
    pub(super) cape_sample: Option<Arc<RgbaImage>>,
    pub(super) default_elytra_sample: Option<Arc<RgbaImage>>,
    pub(super) cape_uv: FaceUvs,
    pub(super) camera_yaw_offset: f32,
    pub(super) camera_inertial_velocity: f32,
    pub(super) camera_drag_velocity: f32,
    /// Seconds the pointer has been still during the current drag.
    pub(super) camera_drag_idle_secs: f32,
    pub(super) camera_drag_active: bool,
    pub(super) orbit_pause_started_at: Option<f64>,
    pub(super) orbit_pause_accumulated_secs: f64,
    pub(super) camera_last_frame_time: Option<f64>,
    pub(super) refresh_on_open_pending: bool,
    /// The user asked for a refresh, which also renews the account's session; the app takes this once.
    pub(super) renewal_requested: bool,
    /// A renewal was asked for, so the first new token is a reason to read the profile again with it.
    pub(super) refetch_on_new_token: bool,
    /// The last profile refresh failed (often because the account's token was still being renewed), so a new token is a reason
    /// to try again.
    pub(super) last_refresh_failed: bool,
}

impl Default for SkinManagerState {
    fn default() -> Self {
        Self {
            active_profile_id: None,
            active_player_name: None,
            access_token: None,
            base_skin_png: None,
            pending_skin_png: None,
            pending_skin_path: None,
            initial_variant: MinecraftSkinVariant::Classic,
            pending_variant: MinecraftSkinVariant::Classic,
            available_capes: Vec::new(),
            initial_cape_id: None,
            pending_cape_id: None,
            show_elytra: false,
            status_message: None,
            save_in_progress: false,
            refresh_in_progress: false,
            worker_rx: None,
            snapshot_rx: None,
            pick_skin_in_progress: false,
            pick_skin_results_rx: None,
            preview_msaa_samples: 1,
            preview_aa_mode: SkinPreviewAaMode::Msaa,
            last_preview_aa_mode: SkinPreviewAaMode::Msaa,
            preview_texel_aa_mode: SkinPreviewTexelAaMode::Off,
            last_preview_texel_aa_mode: SkinPreviewTexelAaMode::Off,
            preview_motion_blur_enabled: false,
            last_preview_motion_blur_enabled: false,
            preview_motion_blur_amount: 0.15,
            last_preview_motion_blur_amount: 0.15,
            preview_motion_blur_shutter_frames: 0.75,
            last_preview_motion_blur_shutter_frames: 0.75,
            preview_motion_blur_sample_count: 5,
            last_preview_motion_blur_sample_count: 5,
            preview_3d_layers_enabled: false,
            last_preview_3d_layers_enabled: false,
            expressions_enabled: false,
            last_expressions_enabled: false,
            cached_expression_layout_hash: None,
            cached_expression_layout: None,
            preview_motion_mode: PreviewMotionMode::Idle,
            preview_motion_blend: 0.0,
            preview_limb_swing: 0.0,
            skin_texture_hash: None,
            skin_sample: None,
            cape_texture_hash: None,
            cape_sample: None,
            default_elytra_sample: None,
            cape_uv: default_cape_uv_layout(),
            camera_yaw_offset: 0.0,
            camera_inertial_velocity: 0.0,
            camera_drag_velocity: 0.0,
            camera_drag_idle_secs: 0.0,
            camera_drag_active: false,
            orbit_pause_started_at: None,
            orbit_pause_accumulated_secs: 0.0,
            camera_last_frame_time: None,
            refresh_on_open_pending: false,
            renewal_requested: false,
            refetch_on_new_token: false,
            last_refresh_failed: false,
        }
    }
}

impl SkinManagerState {
    pub(super) fn apply_preview_settings(&mut self, settings: &super::api::PreviewSettings) {
        self.preview_msaa_samples = settings.msaa_samples.max(1);
        self.preview_aa_mode = settings.aa_mode;
        self.preview_texel_aa_mode = settings.texel_aa_mode;
        self.preview_motion_blur_enabled = settings.motion_blur_enabled;
        self.preview_motion_blur_amount = settings.motion_blur_amount.clamp(0.0, 1.0);
        self.preview_motion_blur_shutter_frames = settings.motion_blur_shutter_frames.max(0.0);
        self.preview_motion_blur_sample_count = settings.motion_blur_sample_count.max(1) as usize;
        self.preview_3d_layers_enabled = settings.layers_3d_enabled;
        self.expressions_enabled = settings.expressions_enabled;
    }

    pub(super) fn sync_active_account(&mut self, active_launch_auth: Option<&LaunchAuthContext>) {
        let Some(auth) = active_launch_auth else {
            if self.active_profile_id.is_some() {
                tracing::warn!(
                    target: "vertexlauncher/skins",
                    "No active launch account any more; the skin manager (and its preview skin) is reset."
                );
                *self = Self::default();
            }
            return;
        };

        let normalized_profile_id = auth.player_uuid.to_ascii_lowercase();
        let profile_changed =
            self.active_profile_id.as_deref() != Some(normalized_profile_id.as_str());
        let token_changed = self.access_token.as_deref() != auth.access_token.as_deref();
        let name_changed = self.active_player_name.as_deref() != Some(auth.player_name.as_str());

        if !profile_changed && !token_changed && !name_changed {
            return;
        }

        if !profile_changed {
            self.access_token = auth.access_token.clone();
            self.active_player_name = Some(auth.player_name.clone());
            // A new token for a profile that never loaded (the refresh ran on the old, expiring token and failed, or had
            // no token at all) gets another try instead of leaving the screen empty.
            if token_changed && auth.access_token.is_some() && (self.base_skin_png.is_none() || self.last_refresh_failed || self.refetch_on_new_token) {
                self.refetch_on_new_token = false;
                self.refresh_on_open_pending = true;
            }
            tracing::info!(
                target: "vertexlauncher/skins",
                display_name = auth.player_name.as_str(),
                token_changed,
                name_changed,
                "Updated skin manager auth context for active profile."
            );
            return;
        }

        self.save_in_progress = false;
        self.refresh_in_progress = false;
        self.worker_rx = None;
        self.pick_skin_in_progress = false;
        self.pick_skin_results_rx = None;
        self.status_message = None;
        self.show_elytra = false;
        self.last_refresh_failed = false;
        self.active_profile_id = Some(normalized_profile_id.clone());
        self.active_player_name = Some(auth.player_name.clone());
        self.access_token = auth.access_token.clone();
        self.base_skin_png = None;
        self.pending_skin_png = None;
        self.pending_skin_path = None;
        self.initial_variant = MinecraftSkinVariant::Classic;
        self.pending_variant = MinecraftSkinVariant::Classic;
        self.available_capes.clear();
        self.initial_cape_id = None;
        self.pending_cape_id = None;
        self.skin_texture_hash = None;
        self.skin_sample = None;
        self.cape_texture_hash = None;
        self.cape_sample = None;
        self.cached_expression_layout_hash = None;
        self.cached_expression_layout = None;
        self.cape_uv = default_cape_uv_layout();
        self.camera_yaw_offset = 0.0;
        self.camera_inertial_velocity = 0.0;
        self.camera_drag_velocity = 0.0;
        self.camera_drag_idle_secs = 0.0;
        self.camera_drag_active = false;
        self.orbit_pause_started_at = None;
        self.orbit_pause_accumulated_secs = 0.0;
        self.camera_last_frame_time = None;

        self.load_snapshot_from_cache_for_profile(normalized_profile_id.as_str());
        // Not started here: the new account's token may not be there yet (it is being refreshed as the account is
        // switched) or another task may still be winding down. `try_consume_open_refresh` starts it as soon as it can,
        // and keeps waiting until then instead of giving up and leaving the screen empty.
        self.refresh_on_open_pending = true;
    }

    /// Starts reading the cached account on a worker; [`Self::poll_snapshot`] shows it when it arrives.
    pub(super) fn load_snapshot_from_cache_for_profile(&mut self, profile_id: &str) {
        let (tx, rx) = mpsc::channel();
        let profile_id = profile_id.to_owned();
        self.snapshot_rx = Some(Arc::new(Mutex::new(rx)));
        launcher_runtime::spawn_blocking_detached(move || {
            let result = auth::load_cached_accounts().map_err(|err| err.to_string());
            let _ = tx.send((profile_id, result));
        });
    }

    pub(super) fn poll_snapshot(&mut self) {
        let Some(rx) = self.snapshot_rx.clone() else {
            return;
        };
        let received = match rx.lock() {
            Ok(rx) => rx.try_recv(),
            Err(_) => Err(mpsc::TryRecvError::Disconnected),
        };
        match received {
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.snapshot_rx = None,
            Ok((profile_id, result)) => {
                self.snapshot_rx = None;
                // The refresh is newer than the cache: once it has landed, or the profile changed, the cache is
                // stale and must not be drawn over it. A refresh that has not started yet (it waits for the account's
                // token) does not make the cache stale, so the profile alone decides.
                let current = self.active_profile_id.as_deref() == Some(profile_id.as_str());
                match result {
                    // A profile that is already loaded is newer than the cache, and the cache carries no skin: applying it would
                    // blank the preview until the refresh in flight lands (every refresh, on a slow connection).
                    Ok(_) if current && self.base_skin_png.is_some() => {}
                    Ok(accounts) if current => {
                        let profile_id_lower = profile_id.to_ascii_lowercase();
                        if let Some(account) = accounts.accounts.iter().find(|account| {
                            account.minecraft_profile.id.to_ascii_lowercase() == profile_id_lower
                        }) {
                            self.apply_account_snapshot(account);
                        }
                    }
                    Ok(_) => {}
                    Err(err) => {
                        tracing::error!(
                            target: "vertexlauncher/skins",
                            error = %err,
                            "Failed to load cached accounts while preparing skin-manager snapshot."
                        );
                        notification::error!("skin_manager", "Failed to load account cache: {err}", err = err);
                    }
                }
            }
        }
    }

    pub(super) fn apply_account_snapshot(&mut self, account: &CachedAccount) {
        self.active_profile_id = Some(account.minecraft_profile.id.to_ascii_lowercase());
        self.active_player_name = Some(account.minecraft_profile.name.clone());
        self.base_skin_png = None;
        self.initial_variant = MinecraftSkinVariant::Classic;
        self.pending_variant = MinecraftSkinVariant::Classic;
        self.pending_skin_png = None;
        self.pending_skin_path = None;
        self.skin_texture_hash = None;
        self.skin_sample = None;
        self.cape_texture_hash = None;
        self.cape_sample = None;
        self.cached_expression_layout_hash = None;
        self.cached_expression_layout = None;
        self.cape_uv = default_cape_uv_layout();

        let mut choices = Vec::with_capacity(account.minecraft_profile.capes.len());
        for cape in &account.minecraft_profile.capes {
            let texture_bytes = cape.texture_png_bytes();
            let texture_size = texture_bytes.as_deref().and_then(decode_image_dimensions);
            choices.push(CapeChoice {
                id: cape.id.clone(),
                label: cape
                    .alias
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .unwrap_or(cape.id.as_str())
                    .to_owned(),
                texture_bytes,
                texture_size,
            });
        }

        self.available_capes = choices;
        self.initial_cape_id = None;
        self.pending_cape_id = None;
    }

    pub(super) fn poll_worker(&mut self) {
        self.poll_snapshot();
        let Some(rx) = self.worker_rx.take() else {
            return;
        };
        let mut keep_rx = true;
        loop {
            let recv_result = match rx.lock() {
                Ok(guard) => guard.try_recv(),
                Err(_) => {
                    self.save_in_progress = false;
                    self.refresh_in_progress = false;
                    notification::error!("skin_manager", "Background profile task lock was poisoned.");
                    keep_rx = false;
                    break;
                }
            };
            match recv_result {
                Ok(WorkerEvent::Refreshed(result)) => {
                    tracing::info!(
                        target: "vertexlauncher/skins",
                        "Skin manager refresh worker completed."
                    );
                    self.refresh_in_progress = false;
                    self.last_refresh_failed = result.is_err();
                    match result {
                        Ok((profile_id, profile)) => {
                            if self.active_profile_id.as_deref() != Some(profile_id.as_str()) {
                                tracing::info!(
                                    target: "vertexlauncher/skins",
                                    display_name = self.active_player_name.as_deref().unwrap_or("unknown"),
                                    "Ignoring refresh result for non-active profile."
                                );
                                keep_rx = false;
                                break;
                            }
                            if self.pending_skin_png.is_none()
                                && self.pending_variant == self.initial_variant
                                && self.pending_cape_id == self.initial_cape_id
                            {
                                self.apply_loaded_profile(profile);
                            }
                        }
                        Err(err) => {
                            tracing::info!(
                                target: "vertexlauncher/skins",
                                error = %err,
                                "Skin manager refresh failed."
                            );
                            notification::error!("skin_manager", "{err}", err = err);
                        }
                    }
                    // The worker is done and its sender gone: stop here, or the next read finds the channel closed and
                    // reports that as a failure.
                    keep_rx = false;
                    break;
                }
                Ok(WorkerEvent::Saved(result)) => {
                    tracing::info!(
                        target: "vertexlauncher/skins",
                        "Skin manager save worker completed."
                    );
                    self.save_in_progress = false;
                    match result {
                        Ok((profile_id, profile)) => {
                            if self.active_profile_id.as_deref() != Some(profile_id.as_str()) {
                                tracing::info!(
                                    target: "vertexlauncher/skins",
                                    display_name = self.active_player_name.as_deref().unwrap_or("unknown"),
                                    "Ignoring save result for non-active profile."
                                );
                                keep_rx = false;
                                break;
                            }
                            self.apply_loaded_profile(profile);
                            notification::info!("skin_manager", "Saved skin and cape changes.");
                        }
                        Err(err) => {
                            tracing::info!(
                                target: "vertexlauncher/skins",
                                error = %err,
                                "Skin manager save failed."
                            );
                            notification::error!("skin_manager", "{err}", err = err);
                        }
                    }
                    keep_rx = false;
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.save_in_progress = false;
                    self.refresh_in_progress = false;
                    tracing::error!(
                        target: "vertexlauncher/skins",
                        "Skin manager worker channel disconnected."
                    );
                    keep_rx = false;
                    break;
                }
            }
        }
        if keep_rx {
            self.worker_rx = Some(rx);
        }
    }

    pub(super) fn poll_pick_skin_result(&mut self) {
        let Some(rx) = self.pick_skin_results_rx.as_ref().cloned() else {
            return;
        };

        let Ok(receiver) = rx.lock() else {
            tracing::error!(
                target: "vertexlauncher/skins",
                "Pick-skin result receiver mutex was poisoned."
            );
            return;
        };
        let Ok(result) = receiver.try_recv() else {
            return;
        };

        self.pick_skin_in_progress = false;
        self.pick_skin_results_rx = None;
        match result {
            Ok((path, bytes)) => {
                self.pending_skin_png = Some(bytes);
                self.pending_skin_path = Some(path);
                self.skin_texture_hash = None;
                self.skin_sample = None;
            }
            Err(err) => {
                tracing::warn!(
                    target: "vertexlauncher/skins",
                    error = %err,
                    "Pick-skin operation failed."
                );
                notification::error!("skin_manager", "{err}", err = err);
            }
        }
    }

    /// Decodes the skin to preview.
    pub(super) fn ensure_skin_texture(&mut self) {
        let Some(bytes) = self.preview_skin_png() else {
                self.skin_texture_hash = None;
            self.skin_sample = None;
            return;
        };

        let mut hasher = DefaultHasher::new();
        bytes.hash(&mut hasher);
        let hash = hasher.finish();
        if self.skin_texture_hash == Some(hash) {
            return;
        }

        let Some(image) = decode_skin_rgba(bytes) else {
            // Keep showing the previous skin rather than nothing, and remember this attempt so it is not repeated every frame.
            tracing::warn!(
                target: "vertexlauncher/skins",
                bytes = bytes.len(),
                "The skin image could not be decoded; keeping the previous preview."
            );
            self.skin_texture_hash = Some(hash);
            return;
        };
        let image = Arc::new(image);
        self.skin_sample = Some(image);
        self.skin_texture_hash = Some(hash);
    }

    pub(super) fn ensure_default_elytra_texture(&mut self) {
        if self.default_elytra_sample.is_some() {
            return;
        }
        let image = Arc::new(default_elytra_texture_image());
        self.default_elytra_sample = Some(image);
    }

    pub(super) fn ensure_cape_texture(&mut self) {
        let Some(bytes) = self.selected_cape_png() else {
                self.cape_texture_hash = None;
            self.cape_sample = None;
            self.cape_uv = default_cape_uv_layout();
            return;
        };

        let mut hasher = DefaultHasher::new();
        bytes.hash(&mut hasher);
        let hash = hasher.finish();
        if self.cape_texture_hash == Some(hash) {
            return;
        }

        let Some(image) = decode_generic_rgba(bytes) else {
                self.cape_texture_hash = None;
            self.cape_sample = None;
            self.cape_uv = default_cape_uv_layout();
            return;
        };
        let image = Arc::new(image);
        self.cape_uv =
            cape_uv_layout([image.width(), image.height()]).unwrap_or_else(default_cape_uv_layout);

        self.cape_sample = Some(image);
        self.cape_texture_hash = Some(hash);
    }

    pub(super) fn preview_skin_png(&self) -> Option<&[u8]> {
        self.pending_skin_png
            .as_deref()
            .or(self.base_skin_png.as_deref())
    }

    pub(super) fn selected_cape_png(&self) -> Option<&[u8]> {
        let selected = self.pending_cape_id.as_deref()?;
        self.available_capes
            .iter()
            .find(|cape| cape.id == selected)
            .and_then(|cape| cape.texture_bytes.as_deref())
    }

    pub(super) fn begin_loading_skin_from_path(&mut self, path: PathBuf) {
        if self.pick_skin_in_progress {
            return;
        }

        let (tx, rx) = mpsc::channel();
        self.pick_skin_in_progress = true;
        self.pick_skin_results_rx = Some(Arc::new(Mutex::new(rx)));
        let _ = tokio_runtime::spawn_detached(async move {
            let result = launcher_runtime::fs::read(path.as_path())
                .await
                .map_err(|err| tr!("Failed to read image: {err}", err = err).into_owned())
                .and_then(|bytes| {
                    if decode_skin_rgba(&bytes).is_none() {
                        Err(
                            tr!("Selected image must be a valid PNG skin (expected 64x64 or 64x32).")
                                .into_owned(),
                        )
                    } else {
                        Ok((path, bytes))
                    }
                });
            if let Err(err) = tx.send(result) {
                tracing::error!(
                    target: "vertexlauncher/skins",
                    error = %err,
                    "Failed to deliver picked skin-file result."
                );
            }
        });
    }

    pub(super) fn begin_loading_skin_from_bytes(&mut self, path: PathBuf, bytes: Vec<u8>) {
        if self.pick_skin_in_progress {
            return;
        }

        let (tx, rx) = mpsc::channel();
        self.pick_skin_in_progress = true;
        self.pick_skin_results_rx = Some(Arc::new(Mutex::new(rx)));
        let _ = tokio_runtime::spawn_detached(async move {
            let result = if decode_skin_rgba(&bytes).is_none() {
                Err(tr!("Selected image must be a valid PNG skin (expected 64x64 or 64x32).").into_owned())
            } else {
                Ok((path, bytes))
            };
            if let Err(err) = tx.send(result) {
                tracing::error!(
                    target: "vertexlauncher/skins",
                    error = %err,
                    "Failed to deliver dropped skin-file result."
                );
            }
        });
    }

    pub(super) fn can_save(&self) -> bool {
        self.access_token
            .as_deref()
            .map(str::trim)
            .is_some_and(|token| !token.is_empty())
            && (self.pending_skin_png.is_some()
                || self.pending_variant != self.initial_variant
                || self.pending_cape_id != self.initial_cape_id)
    }

    pub(super) fn start_refresh(&mut self) {
        if self.refresh_in_progress || self.save_in_progress {
            tracing::info!(
                target: "vertexlauncher/skins",
                refresh_in_progress = self.refresh_in_progress,
                save_in_progress = self.save_in_progress,
                "Skipping profile refresh because another skin task is active."
            );
            return;
        }
        let Some(profile_id) = self.active_profile_id.clone() else {
            return;
        };
        let Some(token) = self
            .access_token
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
        else {
            notification::error!("skin_manager", "Missing Minecraft access token for active account.");
            return;
        };

        tracing::info!(
            target: "vertexlauncher/skins",
            display_name = self.active_player_name.as_deref().unwrap_or("unknown"),
            "Starting skin manager profile refresh."
        );
        self.refresh_in_progress = true;
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(Arc::new(Mutex::new(rx)));
        let profile_id_for_result = profile_id.clone();
        let display_name_for_log = self
            .active_player_name
            .clone()
            .unwrap_or_else(|| "unknown".to_owned());
        tokio_runtime::spawn_blocking_detached(move || {
            let result = fetch_and_cache_profile(profile_id, &token, display_name_for_log.as_str());
            if let Err(err) = tx.send(WorkerEvent::Refreshed(
                result.map(|loaded| (profile_id_for_result, loaded)),
            )) {
                tracing::error!(
                    target: "vertexlauncher/skins",
                    display_name = %display_name_for_log,
                    error = %err,
                    "Failed to deliver skin manager refresh result."
                );
            }
        });
    }

    pub(super) fn try_consume_open_refresh(&mut self) {
        if !self.refresh_on_open_pending {
            return;
        }
        let has_active_profile = self.active_profile_id.is_some();
        let has_token = self
            .access_token
            .as_deref()
            .map(str::trim)
            .is_some_and(|token| !token.is_empty());
        if !has_active_profile || !has_token || self.refresh_in_progress || self.save_in_progress {
            return;
        }

        self.refresh_on_open_pending = false;
        tracing::info!(
            target: "vertexlauncher/skins",
            "Running queued skin manager open-refresh."
        );
        self.start_refresh();
    }

    pub(super) fn start_save(&mut self) {
        if self.save_in_progress || !self.can_save() {
            tracing::info!(
                target: "vertexlauncher/skins",
                save_in_progress = self.save_in_progress,
                can_save = self.can_save(),
                "Skipping skin save request."
            );
            return;
        }
        let Some(profile_id) = self.active_profile_id.clone() else {
            return;
        };
        let Some(token) = self
            .access_token
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
        else {
            notification::error!("skin_manager", "Missing Minecraft access token for active account.");
            return;
        };

        if self.refresh_in_progress {
            self.refresh_in_progress = false;
            self.worker_rx = None;
        }

        self.save_in_progress = true;
        let pending_skin = self.pending_skin_png.clone();
        let base_skin = self.base_skin_png.clone();
        let pending_variant = self.pending_variant;
        let initial_variant = self.initial_variant;
        let pending_cape = self.pending_cape_id.clone();
        let initial_cape = self.initial_cape_id.clone();
        tracing::info!(
            target: "vertexlauncher/skins",
            display_name = self.active_player_name.as_deref().unwrap_or("unknown"),
            has_skin_change = pending_skin.is_some() || pending_variant != initial_variant,
            skin_variant = pending_variant.as_api_str(),
            cape_changed = pending_cape != initial_cape,
            cape_selected = pending_cape.is_some(),
            "Starting skin manager save."
        );
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(Arc::new(Mutex::new(rx)));
        let profile_id_for_result = profile_id.clone();
        let display_name_for_log = self
            .active_player_name
            .clone()
            .unwrap_or_else(|| "unknown".to_owned());

        let _ = tokio_runtime::spawn_detached(async move {
            let result: Result<LoadedProfile, String> = (|| {
                let mut latest_profile: Option<MinecraftProfileState> = None;
                let skin_bytes_to_upload = pending_skin
                    .as_deref()
                    .or(base_skin.as_deref())
                    .filter(|_| pending_skin.is_some() || pending_variant != initial_variant);
                if let Some(bytes) = skin_bytes_to_upload {
                    tracing::info!(
                        target: "vertexlauncher/skins",
                        display_name = display_name_for_log.as_str(),
                        png_bytes = bytes.len(),
                        variant = pending_variant.as_api_str(),
                        reused_existing_skin = pending_skin.is_none(),
                        "Uploading skin to Mojang profile API."
                    );
                    latest_profile = Some(
                        auth::upload_minecraft_skin(&token, bytes, pending_variant)
                            .map_err(|err| format_auth_error(&tr!("upload skin"), &err))?,
                    );
                    tracing::info!(
                        target: "vertexlauncher/skins",
                        display_name = display_name_for_log.as_str(),
                        "Skin upload completed."
                    );
                }

                if pending_cape != initial_cape {
                    if let Some(cape_id) = pending_cape.as_deref() {
                        tracing::info!(
                            target: "vertexlauncher/skins",
                            display_name = display_name_for_log.as_str(),
                            cape_id_present = !cape_id.is_empty(),
                            "Setting active cape via Mojang profile API."
                        );
                        latest_profile = Some(
                            auth::set_active_minecraft_cape(&token, cape_id)
                                .map_err(|err| format_auth_error(&tr!("set cape"), &err))?,
                        );
                        tracing::info!(
                            target: "vertexlauncher/skins",
                            display_name = display_name_for_log.as_str(),
                            "Cape activation completed."
                        );
                    } else {
                        tracing::info!(
                            target: "vertexlauncher/skins",
                            display_name = display_name_for_log.as_str(),
                            "Clearing active cape via Mojang profile API."
                        );
                        latest_profile = Some(
                            auth::clear_active_minecraft_cape(&token)
                                .map_err(|err| format_auth_error(&tr!("clear cape"), &err))?,
                        );
                        tracing::info!(
                            target: "vertexlauncher/skins",
                            display_name = display_name_for_log.as_str(),
                            "Cape clear completed."
                        );
                    }
                }

                if let Some(profile) = latest_profile {
                    tracing::info!(
                        target: "vertexlauncher/skins",
                        display_name = display_name_for_log.as_str(),
                        skins = profile.skins.len(),
                        capes = profile.capes.len(),
                        "Using profile payload returned by Mojang mutation endpoint."
                    );
                    update_cached_profile(
                        profile_id.as_str(),
                        &profile,
                        display_name_for_log.as_str(),
                    )?;
                    Ok(LoadedProfile::from_profile(profile))
                } else {
                    fetch_and_cache_profile(profile_id, &token, display_name_for_log.as_str())
                }
            })();
            if let Err(err) = tx.send(WorkerEvent::Saved(
                result.map(|loaded| (profile_id_for_result, loaded)),
            )) {
                tracing::error!(
                    target: "vertexlauncher/skins",
                    display_name = %display_name_for_log,
                    error = %err,
                    "Failed to deliver skin manager save result."
                );
            }
        });
    }

    pub(super) fn apply_loaded_profile(&mut self, profile: LoadedProfile) {
        self.active_player_name = Some(profile.player_name);
        self.base_skin_png = profile.active_skin_png;
        self.pending_skin_png = None;
        self.pending_skin_path = None;
        self.initial_variant = profile.skin_variant;
        self.pending_variant = profile.skin_variant;
        self.available_capes = profile.capes;
        self.initial_cape_id = profile.active_cape_id.clone();
        self.pending_cape_id = profile.active_cape_id;
        // The pictures on screen stay until `ensure_skin_texture` / `ensure_cape_texture` have decoded the new ones (they clear them
        // themselves when the profile has none): clearing here made the preview vanish for as long as a reload took, or for good if
        // the new skin did not decode.
        self.skin_texture_hash = None;
        self.cape_texture_hash = None;
        self.cached_expression_layout_hash = None;
        self.cached_expression_layout = None;
    }

    pub(super) fn begin_manual_camera_control(&mut self, now: f64) {
        if self.orbit_pause_started_at.is_none() {
            self.orbit_pause_started_at = Some(now);
        }
    }

    pub(super) fn finish_manual_camera_control(&mut self, now: f64) {
        if let Some(started_at) = self.orbit_pause_started_at.take() {
            self.orbit_pause_accumulated_secs += (now - started_at).max(0.0);
        }
    }

    pub(super) fn effective_orbit_time(&self, now: f64) -> f64 {
        let paused_now = self
            .orbit_pause_started_at
            .map(|started_at| (now - started_at).max(0.0))
            .unwrap_or(0.0);
        (now - self.orbit_pause_accumulated_secs - paused_now).max(0.0)
    }

    pub(super) fn consume_frame_dt(&mut self, now: f64) -> f32 {
        let dt = self
            .camera_last_frame_time
            .map(|previous| (now - previous).max(0.0) as f32)
            .unwrap_or(0.0);
        self.camera_last_frame_time = Some(now);
        dt
    }

    pub(super) fn refresh_expression_layout_cache(&mut self) {
        if !self.expressions_enabled {
            self.cached_expression_layout_hash = None;
            self.cached_expression_layout = None;
            return;
        }
        let Some(sample) = self.skin_sample.as_ref() else {
            self.cached_expression_layout_hash = None;
            self.cached_expression_layout = None;
            return;
        };
        let hash = hash_preview_image(sample);
        if self.cached_expression_layout_hash == Some(hash) {
            return;
        }
        self.cached_expression_layout_hash = Some(hash);
        self.cached_expression_layout = detect_expression_layout(sample);
        if let Some(layout) = self.cached_expression_layout {
            tracing::info!(
                target: "vertexlauncher/skins_expressions",
                eye_id = layout.eye.id,
                eye_family = ?layout.eye.family,
                eye_offset = ?layout.eye.offset,
                brow_id = layout.brow.map(|brow| brow.id),
                "Detected skin expression layout."
            );
        }
    }
}
