//! Images for the SE5 UI: instance thumbnails, account avatars, screenshots, icons from the web.
//!
//! Every picture is a managed texture asset of the engine (`Assets::load_texture_managed`). The engine decodes it off the
//! render thread (shrunk to the size it is drawn at), reloads it in place when its file changes or appears, releases
//! pictures nothing draws and brings them back when drawn again, and looks after the graphics device changing. This
//! file only maps the launcher's keys to assets; there is no decoding, uploading, retrying or eviction here.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use vertex_shell::sturdy::Engine;
use vertex_shell::sturdy::assets::{Asset, RendererTextureHandle, TextureDetail, TextureLoadOptions};

/// Textures the engine keeps resident at once; beyond this the ones drawn least recently are released (and come back by
/// themselves when drawn).
const RESIDENT_TEXTURES: u64 = 192;

/// Longest edge of a texture made from a picture, whatever size it is drawn at.
const MAX_TEXTURE_EDGE: u32 = 2560;

#[derive(Clone)]
pub enum ImageSource {
    File(PathBuf),
    Bytes(Arc<[u8]>),
    /// Downloaded on a worker (project icons from Modrinth/CurseForge), then handed to the engine as bytes.
    Url(String),
}

/// A texture ready to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub texture: RendererTextureHandle,
    pub width: u32,
    pub height: u32,
}

impl Picture {
    pub fn aspect(&self) -> f32 {
        if self.height == 0 {
            1.0
        } else {
            self.width as f32 / self.height as f32
        }
    }
}

/// Downloads that failed so far, and when the next try is allowed (a network error is usually temporary).
struct DownloadFailure {
    attempts: u8,
    retry_at: std::time::Instant,
}

const MAX_DOWNLOAD_ATTEMPTS: u8 = 5;
const FIRST_RETRY_DELAY: std::time::Duration = std::time::Duration::from_secs(1);

/// A finished download: the key, the size it will be drawn at, and the file it was saved to.
type Downloaded = (String, u32, Result<PathBuf, String>);

pub struct ImageCache {
    assets: HashMap<String, Asset>,
    /// Downloads in flight, and the ones that failed.
    downloading: HashMap<String, ()>,
    failed_downloads: HashMap<String, DownloadFailure>,
    /// Keys whose picture the engine could not decode (as of the last `get`).
    undecodable: std::collections::HashSet<String>,
    /// The size of each picture as of the last time the engine had it showing; a gallery lays itself out from these.
    sizes: HashMap<String, (u32, u32)>,
    tx: mpsc::Sender<Downloaded>,
    rx: mpsc::Receiver<Downloaded>,
    limit_set: bool,
    /// Downloads running at once (the "download concurrency" setting). Each holds a pool thread and its whole file in memory, so a page of
    /// project icons is fetched in batches rather than all at the same time.
    max_concurrent_downloads: usize,
    /// Memory trimming after loads: how many pictures there were at the last look, when one was last added, when memory was last
    /// returned, and whether anything has loaded since.
    trimmed_at_count: usize,
    last_load: std::time::Instant,
    last_trim: std::time::Instant,
    untrimmed: bool,
}

impl Default for ImageCache {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            assets: HashMap::new(),
            downloading: HashMap::new(),
            failed_downloads: HashMap::new(),
            undecodable: std::collections::HashSet::new(),
            sizes: HashMap::new(),
            tx,
            rx,
            limit_set: false,
            max_concurrent_downloads: 1,
            trimmed_at_count: 0,
            last_load: std::time::Instant::now(),
            last_trim: std::time::Instant::now(),
            untrimmed: false,
        }
    }
}

fn options(max_dimension: u32) -> TextureLoadOptions {
    let limit = if max_dimension == 0 {
        MAX_TEXTURE_EDGE
    } else {
        max_dimension.clamp(64, MAX_TEXTURE_EDGE)
    };
    TextureLoadOptions {
        max_dimension: limit,
        ..TextureLoadOptions::default()
    }
}

impl ImageCache {
    /// The picture for `key`, starting its load on first use. `max_dimension` is how big it will be drawn at most, so a
    /// large screenshot does not become a large texture for a thumbnail. `None` until the first pixels are there.
    pub fn get(
        &mut self,
        engine: &mut Engine<'_>,
        key: &str,
        source: impl FnOnce() -> ImageSource,
        max_dimension: u32,
    ) -> Option<Picture> {
        if !self.assets.contains_key(key) && !self.downloading.contains_key(key) {
            let retry_blocked = self
                .failed_downloads
                .get(key)
                .is_some_and(|failure| {
                    failure.attempts >= MAX_DOWNLOAD_ATTEMPTS
                        || std::time::Instant::now() < failure.retry_at
                });
            if !retry_blocked {
                match source() {
                    ImageSource::File(path) => {
                        let loaded = engine.assets().load_texture_managed(
                            path.to_string_lossy(),
                            options(max_dimension),
                            key,
                        );
                        match loaded {
                            Ok(asset) => {
                                self.assets.insert(key.to_owned(), asset);
                            }
                            Err(err) => {
                                tracing::debug!(target: "vertexlauncher/se5/images", "Could not load image {key}: {err:?}");
                            }
                        }
                    }
                    ImageSource::Bytes(bytes) => {
                        let loaded = engine.assets().create_texture_managed_from_bytes(
                            key,
                            &bytes,
                            options(max_dimension),
                            key,
                        );
                        match loaded {
                            Ok(asset) => {
                                self.assets.insert(key.to_owned(), asset);
                            }
                            Err(err) => {
                                tracing::debug!(target: "vertexlauncher/se5/images", "Could not load image {key}: {err:?}");
                            }
                        }
                    }
                    ImageSource::Url(_) if self.downloading.len() >= self.max_concurrent_downloads => {
                        // Asked for again next frame, when a slot may be free.
                    }
                    ImageSource::Url(url) => {
                        self.downloading.insert(key.to_owned(), ());
                        let tx = self.tx.clone();
                        let key = key.to_owned();
                        // Waiting on the network would tie up one of the engine's workers, so it stays on the blocking pool.
                        launcher_runtime::spawn_blocking_detached(move || {
                            let result = download_to_cache(&url);
                            let _ = tx.send((key, max_dimension, result));
                        });
                    }
                }
            }
        }
        let asset = *self.assets.get(key)?;
        let mut assets = engine.assets();
        let progress = assets.texture_progress(asset).ok()?;
        if progress.detail == TextureDetail::Failed {
            self.undecodable.insert(key.to_owned());
        } else {
            self.undecodable.remove(key);
        }
        // A texture the engine released keeps the size of its picture (so layouts do not jump) and shows nothing until it
        // is drawn again, which the engine notices; only the 1x1 stand-in of a load that has not produced anything yet is
        // "not there".
        let showing = matches!(progress.detail, TextureDetail::Partial | TextureDetail::Complete)
            || progress.size.x > 1
            || progress.size.y > 1;
        if !showing {
            return None;
        }
        let texture = assets.texture_handle(asset).ok()?;
        self.sizes.insert(key.to_owned(), (progress.size.x, progress.size.y));
        Some(Picture {
            texture,
            width: progress.size.x,
            height: progress.size.y,
        })
    }

    /// The size (in pixels, of the texture the engine made; its aspect is the picture's) of `key` once the engine has had it
    /// showing, without starting a load. Keeps its last value while the picture is released or reloading.
    pub fn known_size(&self, key: &str) -> Option<(u32, u32)> {
        self.sizes.get(key).copied()
    }

    /// Whether `key` failed to load (so the caller can draw a placeholder instead of waiting): the engine could not decode
    /// it as of the last `get`, or a download was given up on. A file that failed because it was missing or half written
    /// loads by itself when it appears or finishes, and this turns false again then.
    pub fn failed(&self, key: &str) -> bool {
        self.undecodable.contains(key)
            || self
                .failed_downloads
                .get(key)
                .is_some_and(|failure| failure.attempts >= MAX_DOWNLOAD_ATTEMPTS)
    }

    /// Loads `key` again from its source now. The engine already reloads files that change on their own; this is for when
    /// the caller knows better.
    pub fn invalidate(&mut self, engine: &mut Engine<'_>, key: &str) {
        self.failed_downloads.remove(key);
        if let Some(asset) = self.assets.get(key) {
            let _ = engine.assets().reload(*asset);
        }
    }

    /// Hands finished downloads to the engine and sets how many may run at once. Call once per frame.
    pub fn pump(&mut self, engine: &mut Engine<'_>, max_concurrent_downloads: u32) {
        self.max_concurrent_downloads = max_concurrent_downloads.max(1) as usize;
        if !self.limit_set {
            self.limit_set = true;
            engine
                .assets()
                .set_texture_residency_limit(RESIDENT_TEXTURES);
        }
        while let Ok((key, max_dimension, result)) = self.rx.try_recv() {
            self.downloading.remove(&key);
            match result {
                Ok(path) => {
                    self.failed_downloads.remove(&key);
                    // Loaded from its file: the engine keeps a path, not a copy of the download for as long as the picture lives.
                    match engine.assets().load_texture_managed(
                        path.to_string_lossy(),
                        options(max_dimension),
                        &key,
                    ) {
                        Ok(asset) => {
                            self.assets.insert(key, asset);
                        }
                        Err(err) => {
                            tracing::debug!(target: "vertexlauncher/se5/images", "Could not load image {key}: {err:?}");
                            self.failed_downloads.insert(
                                key,
                                DownloadFailure {
                                    attempts: MAX_DOWNLOAD_ATTEMPTS,
                                    retry_at: std::time::Instant::now(),
                                },
                            );
                        }
                    }
                }
                Err(err) => {
                    tracing::debug!(target: "vertexlauncher/se5/images", "Could not download image {key}: {err}");
                    let attempts = self
                        .failed_downloads
                        .get(&key)
                        .map_or(0, |failure| failure.attempts)
                        .saturating_add(1);
                    // Doubling pause: 1 s, 2 s, 4 s, 8 s, then the picture is given up on.
                    let pause = FIRST_RETRY_DELAY * (1_u32 << (attempts - 1).min(8));
                    self.failed_downloads.insert(
                        key,
                        DownloadFailure {
                            attempts,
                            retry_at: std::time::Instant::now() + pause,
                        },
                    );
                }
            }
        }
        self.trim_after_loading();
    }
}

impl ImageCache {
    /// Gives the allocator's freed memory back to the OS after pictures load. Decoding a picture takes several full-size buffers that
    /// are freed again at once, and glibc keeps them in its arenas: a gallery of 120 thumbnails left 300 MiB resident that one
    /// `malloc_trim` returned. Runs when loading goes quiet, or every few seconds while it keeps going, and never on the UI thread.
    fn trim_after_loading(&mut self) {
        let now = std::time::Instant::now();
        if self.assets.len() != self.trimmed_at_count {
            self.trimmed_at_count = self.assets.len();
            self.last_load = now;
            self.untrimmed = true;
        }
        let quiet = now.duration_since(self.last_load) >= TRIM_QUIET_AFTER;
        let overdue = now.duration_since(self.last_trim) >= TRIM_AT_LEAST_EVERY;
        if self.untrimmed && (quiet || overdue) {
            self.untrimmed = false;
            self.last_trim = now;
            launcher_runtime::spawn_blocking_detached(launcher_runtime::release_memory_to_os);
        }
    }
}

/// How long no new picture has to have been asked for before the memory it used is returned.
const TRIM_QUIET_AFTER: std::time::Duration = std::time::Duration::from_secs(1);
/// The longest a steady stream of loads goes without a trim.
const TRIM_AT_LEAST_EVERY: std::time::Duration = std::time::Duration::from_secs(3);

/// Largest remote image accepted; project icons and banners are far below this.
const MAX_DOWNLOAD_BYTES: u64 = 16 * 1024 * 1024;

/// Downloads `url` into the image cache folder (named after the address, so a picture seen before is not fetched again) and returns
/// the file.
fn download_to_cache(url: &str) -> Result<PathBuf, String> {
    let folder = app_paths::cache_root().join("images");
    std::fs::create_dir_all(&folder).map_err(|err| format!("failed to make {}: {err}", folder.display()))?;
    let path = folder.join(format!("{:016x}", stable_hash(url)));
    if path.is_file() {
        return Ok(path);
    }
    let bytes = download(url)?;
    // Written whole under another name first: the engine reloads a file the moment it changes, so it must never see half of one.
    let partial = path.with_extension("part");
    std::fs::write(&partial, &bytes).map_err(|err| format!("failed to save {url}: {err}"))?;
    std::fs::rename(&partial, &path).map_err(|err| format!("failed to save {url}: {err}"))?;
    Ok(path)
}

/// FNV-1a: the same address names the same file in every run (the standard hasher does not promise that).
fn stable_hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut response = ureq::get(url)
        .call()
        .map_err(|err| format!("failed to download {url}: {err}"))?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(MAX_DOWNLOAD_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("failed to read {url}: {err}"))?;
    Ok(bytes)
}
