// WebDAV gateway module: exposes OneDrive / SharePoint libraries as a
// loopback WebDAV server that Explorer / Finder can mount natively.
//
// Layout: server.rs (listener + auth + routing), fs.rs (Graph translation),
// cache.rs (metadata cache), mounts.rs (persistence), platform.rs (OS mount
// helpers + Windows diagnostics), commands.rs (Tauri commands).

pub mod cache;
pub mod commands;
pub mod fs;
pub mod mounts;
pub mod platform;
pub mod server;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use dav_server::DavHandler;

use crate::webdav::fs::GraphDavFs;
use crate::webdav::mounts::{
    validate_mount_id, MountConfig, MountEntry, MountStore, GATEWAY_USERNAME,
};
use crate::webdav::server::{MountMap, MountRuntime, ServerShared};

/// Sharable handle around [`WebDavManagerInner`]; managed as Tauri state and
/// cloned into the server's accept loop.
#[derive(Clone)]
pub struct WebDavManager {
    inner: Arc<WebDavManagerInner>,
}

struct WebDavManagerInner {
    app: tauri::AppHandle,
    store: MountStore,
    state: tokio::sync::RwLock<ManagerState>,
}

struct ManagerState {
    config: MountConfig,
    running: bool,
    port: u16,
    mounts: MountMap,
}

/// Status payload for the settings UI.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MountStatus {
    #[serde(flatten)]
    pub entry: MountEntry,
    /// Full WebDAV URL of the mount (gateway base + /m/{id}).
    pub url: String,
    /// Best-effort OS-level mount detection (letters on Windows, /Volumes scan
    /// on macOS); `false` does not rule out a manual mount we cannot see.
    pub mounted: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavStatus {
    pub running: bool,
    pub port: u16,
    pub base_url: String,
    pub mounts: Vec<MountStatus>,
}

/// Credentials + URL for third-party WebDAV clients (RaiDrive etc.) when the
/// OS client is unavailable (e.g. Windows Home).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MountConnectionInfo {
    pub url: String,
    pub username: String,
    pub password: String,
}

impl WebDavManager {
    pub fn new(app: tauri::AppHandle, data_dir: &std::path::Path) -> Self {
        Self {
            inner: Arc::new(WebDavManagerInner {
                app,
                store: MountStore::new(data_dir),
                state: tokio::sync::RwLock::new(ManagerState {
                    config: MountConfig::default(),
                    running: false,
                    port: 0,
                    mounts: Arc::new(RwLock::new(HashMap::new())),
                }),
            }),
        }
    }

    pub fn app_handle(&self) -> &tauri::AppHandle {
        &self.inner.app
    }

    /// Start the loopback listener and register all persisted mounts.
    /// Idempotent: returns the bound port when already running. The bound
    /// port is written back to the persisted config so gateway URLs stay
    /// stable across restarts (OS remembered credentials keep working).
    pub async fn start(&self) -> Result<u16, String> {
        let mut state = self.inner.state.write().await;
        if state.running {
            return Ok(state.port);
        }

        // Load persisted config fresh (single writer; manager owns the file).
        state.config = self.inner.store.load();

        let (listener, port) =
            server::bind_listener(state.config.port)
                .await
                .map_err(|e| format!("failed to bind WebDAV listener: {}", e))?;
        if state.config.port != port {
            state.config.port = port;
        }
        self.inner.store.save(&state.config)?;

        for entry in state.config.mounts.clone() {
            let runtime = self.build_runtime(&entry);
            state
                .mounts
                .write()
                .expect("mount map poisoned")
                .insert(entry.mount_id.clone(), runtime);
        }

        let shared = ServerShared {
            mounts: Arc::clone(&state.mounts),
            password: state.config.gateway_password.clone(),
            port,
        };
        tauri::async_runtime::spawn(server::accept_loop(listener, shared));

        state.running = true;
        state.port = port;
        Ok(port)
    }

    fn build_runtime(&self, entry: &MountEntry) -> MountRuntime {
        let fs = GraphDavFs::new(
            self.inner.app.clone(),
            entry.cloud_env.clone(),
            entry.home_account_id.clone(),
            entry.drive_id.clone(),
            entry.root_item_id.clone(),
        );
        let handler = DavHandler::builder()
            .filesystem(Box::new(fs))
            // Fake locksystem advertises DAV class 2 (Office needs LOCK/UNLOCK
            // to succeed before saving); enforcement is pointless behind a
            // single-user gateway, so the fake one stays.
            .locksystem(dav_server::fakels::FakeLs::new())
            .strip_prefix(format!("/m/{}", entry.mount_id))
            .autoindex(false)
            .hide_symlinks(true)
            .read_buf_size(256 * 1024)
            .principal(GATEWAY_USERNAME)
            .build_handler();
        MountRuntime {
            entry: entry.clone(),
            handler,
        }
    }

    fn mount_url(port: u16, mount_id: &str) -> String {
        format!("http://127.0.0.1:{}/m/{}", port, mount_id)
    }

    pub async fn create_mount(&self, entry: MountEntry) -> Result<MountEntry, String> {
        let mut state = self.inner.state.write().await;
        validate_mount_id(&entry.mount_id).map_err(|_| "invalid_mount_id".to_string())?;
        if state
            .config
            .mounts
            .iter()
            .any(|m| m.mount_id == entry.mount_id)
        {
            return Err("duplicate_mount_id".to_string());
        }
        if state
            .config
            .mounts
            .iter()
            .any(|m| {
                m.cloud_env == entry.cloud_env
                    && m.home_account_id == entry.home_account_id
                    && m.drive_id == entry.drive_id
                    && m.root_item_id == entry.root_item_id
            })
        {
            return Err("duplicate_mount".to_string());
        }
        state
            .mounts
            .write()
            .expect("mount map poisoned")
            .insert(entry.mount_id.clone(), self.build_runtime(&entry));
        state.config.mounts.push(entry.clone());
        self.inner.store.save(&state.config)?;
        Ok(entry)
    }

    pub async fn delete_mount(&self, mount_id: &str) -> Result<(), String> {
        let mut state = self.inner.state.write().await;
        let before = state.config.mounts.len();
        state.config.mounts.retain(|m| m.mount_id != mount_id);
        if state.config.mounts.len() == before {
            return Err("mount_not_found".to_string());
        }
        state
            .mounts
            .write()
            .expect("mount map poisoned")
            .remove(mount_id);
        self.inner.store.save(&state.config)?;
        Ok(())
    }

    /// Change a mount's URL path segment (`/m/{id}`). The gateway routes by
    /// exact id match, so OS mappings made against the old URL keep pointing
    /// there and must be unmounted + re-mounted after a rename.
    pub async fn rename_mount(&self, mount_id: &str, new_id: &str) -> Result<MountEntry, String> {
        let new_id = new_id.trim();
        validate_mount_id(new_id).map_err(|_| "invalid_mount_id".to_string())?;
        let mut state = self.inner.state.write().await;
        let Some(entry) = state
            .config
            .mounts
            .iter()
            .find(|m| m.mount_id == mount_id)
            .cloned()
        else {
            return Err("mount_not_found".to_string());
        };
        if new_id == entry.mount_id {
            return Ok(entry);
        }
        if state.config.mounts.iter().any(|m| m.mount_id == new_id) {
            return Err("duplicate_mount_id".to_string());
        }
        let mut updated = entry.clone();
        updated.mount_id = new_id.to_string();
        {
            let mut map = state.mounts.write().expect("mount map poisoned");
            map.remove(&entry.mount_id);
            map.insert(new_id.to_string(), self.build_runtime(&updated));
        }
        let stored = state
            .config
            .mounts
            .iter_mut()
            .find(|m| m.mount_id == mount_id)
            .expect("entry found above under the same write lock");
        *stored = updated.clone();
        self.inner.store.save(&state.config)?;
        Ok(updated)
    }

    pub async fn set_drive_letter(&self, mount_id: &str, letter: Option<String>) -> Result<(), String> {
        let mut state = self.inner.state.write().await;
        let Some(entry) = state
            .config
            .mounts
            .iter_mut()
            .find(|m| m.mount_id == mount_id)
        else {
            return Err("mount_not_found".to_string());
        };
        entry.drive_letter = letter;
        self.inner.store.save(&state.config)?;
        Ok(())
    }

    async fn set_auto_mount(&self, mount_id: &str, value: bool) -> Result<(), String> {
        let mut state = self.inner.state.write().await;
        let Some(entry) = state
            .config
            .mounts
            .iter_mut()
            .find(|m| m.mount_id == mount_id)
        else {
            return Err("mount_not_found".to_string());
        };
        if entry.auto_mount != value {
            entry.auto_mount = value;
            self.inner.store.save(&state.config)?;
        }
        Ok(())
    }

    /// OS clients call back into the loopback server while mounting. Keep
    /// these synchronous calls off the async workers serving those requests.
    pub async fn mount(&self, mount_id: &str) -> Result<String, String> {
        let (entry, info, port) = self.connection_info(mount_id).await?;
        #[cfg(windows)]
        let auto_letter = entry.drive_letter.is_none();
        let point = tokio::task::spawn_blocking(move || {
            platform::mount_drive(
                port,
                &entry.mount_id,
                &info.username,
                &info.password,
                entry.drive_letter.as_deref(),
            )
        })
        .await
        .map_err(|e| e.to_string())??;

        // Remember auto-assigned letters so remounts (and unmount) reuse them.
        #[cfg(windows)]
        if auto_letter && point.len() == 2 && point.ends_with(':') {
            let _ = self
                .set_drive_letter(mount_id, Some(point[..1].to_string()))
                .await;
        }
        self.set_auto_mount(mount_id, true).await?;
        Ok(point)
    }

    /// Detach without changing the user's working set when quitting.
    pub async fn detach(&self, mount_id: &str) -> Result<(), String> {
        let (entry, _, port) = self.connection_info(mount_id).await?;
        tokio::task::spawn_blocking(move || {
            platform::unmount_drive(port, &entry.mount_id, entry.drive_letter.as_deref())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn unmount(&self, mount_id: &str) -> Result<(), String> {
        self.detach(mount_id).await?;
        self.set_auto_mount(mount_id, false).await
    }

    /// Re-mount the user's working set after the gateway is up: every entry
    /// flagged `auto_mount` that is not currently mapped. Best-effort — one
    /// failure (logged-out account, stale letter) must not block the others,
    /// and its flag stays set so the next start retries.
    pub async fn restore_auto_mounts(&self) {
        let status = self.status().await;
        let targets: Vec<String> = status
            .mounts
            .iter()
            .filter(|m| m.entry.auto_mount && !m.mounted)
            .map(|m| m.entry.mount_id.clone())
            .collect();
        for mount_id in targets {
            if let Err(e) = self.mount(&mount_id).await {
                // Must reach the log file: an eprintln is invisible for a
                // windowed app, and a silently failed restore reads to the
                // user as "the app says mounted but Explorer shows nothing".
                log::warn!("[webdav] auto-restore mount {} failed: {}", mount_id, e);
            }
        }
    }

    pub async fn status(&self) -> WebDavStatus {
        let state = self.inner.state.read().await;
        let running = state.running;
        let port = state.port;
        let entries = state.config.mounts.clone();
        drop(state);
        let mut mounts: Vec<_> = entries
            .into_iter()
            .map(|entry| MountStatus {
                url: if running { Self::mount_url(port, &entry.mount_id) } else { String::new() },
                entry,
                mounted: false,
            })
            .collect();
        if running && !mounts.is_empty() {
            // Never hold the configuration lock during an OS/DBus query.
            let mut probed = mounts.clone();
            match tokio::task::spawn_blocking(move || {
                for mount in &mut probed {
                    let entry = &mount.entry;
                    mount.mounted = platform::detect_mounted(port, &entry.mount_id, entry.drive_letter.as_deref());
                }
                probed
            }).await {
                Ok(status) => mounts = status,
                Err(e) => log::warn!("[webdav] cannot query mounts: {e}"),
            }
        }
        WebDavStatus {
            running,
            port,
            base_url: if running { format!("http://127.0.0.1:{port}") } else { String::new() },
            mounts,
        }
    }

    /// Lookup one mount + gateway credentials (for OS mount and copy-out).
    pub async fn connection_info(&self, mount_id: &str) -> Result<(MountEntry, MountConnectionInfo, u16), String> {
        let state = self.inner.state.read().await;
        if !state.running {
            return Err("server_not_running".to_string());
        }
        let entry = state
            .config
            .mounts
            .iter()
            .find(|m| m.mount_id == mount_id)
            .cloned()
            .ok_or_else(|| "mount_not_found".to_string())?;
        let info = MountConnectionInfo {
            url: Self::mount_url(state.port, mount_id),
            username: GATEWAY_USERNAME.to_string(),
            password: state.config.gateway_password.clone(),
        };
        Ok((entry, info, state.port))
    }
}

/// Generate a fresh random mount id (URL-safe, 12 hex chars).
pub fn generate_mount_id() -> String {
    use rand::Rng;
    let mut bytes = [0u8; 6];
    rand::thread_rng().fill(&mut bytes);
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}
