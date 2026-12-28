// Mount point definitions and persistence for the WebDAV gateway.
//
// Mounts live in `webdav-mounts.json` next to the other config files, NOT in
// config.json: the gateway credential is stored alongside them and must never
// leak into the config export/backup payload.

use std::fs;
use std::path::{Path, PathBuf};

use rand::Rng;

use crate::auth::cloud_config::CloudEnvironment;

const MOUNTS_FILE_NAME: &str = "webdav-mounts.json";
/// User name presented to the OS WebDAV client. A single global credential
/// pair guards the whole gateway: Windows allows only one credential set per
/// server, so per-mount passwords would fail the second mount with
/// ERROR_SESSION_CREDENTIAL_CONFLICT (1219).
pub const GATEWAY_USERNAME: &str = "shareonelist";

/// One mountable cloud location bound to a single account (session isolation
/// comes from (cloud_env, home_account_id), matching AuthModule's keying).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MountEntry {
    /// Short random id used in the gateway URL path.
    pub mount_id: String,
    pub cloud_env: CloudEnvironment,
    pub home_account_id: String,
    pub drive_id: String,
    /// Graph item id of the exposed subtree; empty string = drive root.
    #[serde(default)]
    pub root_item_id: String,
    pub label: String,
    /// Preferred Windows drive letter (e.g. "Z"); None = auto-pick at mount time.
    #[serde(default)]
    pub drive_letter: Option<String>,
    /// User's working set: when true, the gateway re-mounts this entry on
    /// app start. Set by mounting, cleared by an explicit unmount — NOT by
    /// the quit-time auto-unmount, so "unmount and quit" restores the mount
    /// on the next launch.
    #[serde(default)]
    pub auto_mount: bool,
}

/// Persisted gateway config: mount list + the gateway Basic-auth password.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MountConfig {
    pub mounts: Vec<MountEntry>,
    /// Loopback-only secret; guards the gateway, never a Graph credential.
    pub gateway_password: String,
    /// Preferred port; the listener walks upward from here when busy and
    /// writes the bound port back so OS-side remembered URLs keep working.
    #[serde(default = "default_port")]
    pub port: u16,
}

fn default_port() -> u16 {
    3980
}

impl Default for MountConfig {
    fn default() -> Self {
        Self {
            mounts: Vec::new(),
            gateway_password: generate_password(),
            port: default_port(),
        }
    }
}

/// 32-byte random password, hex encoded (64 chars).
pub fn generate_password() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill(&mut bytes);
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Longest accepted mount id (random ids are 12 hex chars).
pub const MOUNT_ID_MAX_LEN: usize = 32;

/// A mount id is a URL path segment (`/m/{id}`): 1..=32 chars from
/// ASCII letters, digits, `-` and `_`. Percent-encoded segments (spaces,
/// CJK, ...) are rejected outright — the Windows WebDAV redirector
/// mishandles encoded paths.
pub fn validate_mount_id(id: &str) -> Result<(), &'static str> {
    if id.is_empty() {
        return Err("empty");
    }
    if id.len() > MOUNT_ID_MAX_LEN {
        return Err("too_long");
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("invalid_chars");
    }
    Ok(())
}

/// Loads and saves `webdav-mounts.json` with the same tolerate-corruption
/// policy as the rest of the config layer: a missing or invalid file falls
/// back to a fresh default (which regenerates the gateway password).
pub struct MountStore {
    path: PathBuf,
}

impl MountStore {
    pub fn new(base_path: &Path) -> Self {
        Self {
            path: base_path.join(MOUNTS_FILE_NAME),
        }
    }

    pub fn load(&self) -> MountConfig {
        match fs::read_to_string(&self.path) {
            Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
            Err(_) => MountConfig::default(),
        }
    }

    pub fn save(&self, config: &MountConfig) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            if !parent.exists() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        let json = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            // The gateway password is stored alongside the mount definitions.
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&self.path)
                .map_err(|e| e.to_string())?;
            file.set_permissions(fs::Permissions::from_mode(0o600))
                .map_err(|e| e.to_string())?;
            file.write_all(json.as_bytes()).map_err(|e| e.to_string())
        }
        #[cfg(not(unix))]
        fs::write(&self.path, json).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_missing_file_returns_default_with_password() {
        let dir = tempfile::tempdir().unwrap();
        let store = MountStore::new(dir.path());
        let config = store.load();
        assert!(config.mounts.is_empty());
        assert_eq!(config.port, 3980);
        assert_eq!(config.gateway_password.len(), 64);
    }

    #[test]
    fn load_invalid_json_falls_back_to_default() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(MOUNTS_FILE_NAME), "not json {{{").unwrap();
        let store = MountStore::new(dir.path());
        let config = store.load();
        assert!(config.mounts.is_empty());
        assert!(!config.gateway_password.is_empty());
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = MountStore::new(dir.path());
        let mut config = MountConfig::default();
        config.mounts.push(MountEntry {
            mount_id: "abc123".to_string(),
            cloud_env: CloudEnvironment::China,
            home_account_id: "acc".to_string(),
            drive_id: "drive".to_string(),
            root_item_id: String::new(),
            label: "站点/文档库".to_string(),
            drive_letter: Some("Z".to_string()),
            auto_mount: true,
        });
        config.port = 3990;
        store.save(&config).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&store.path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }

        let loaded = store.load();
        assert_eq!(loaded.port, 3990);
        assert_eq!(loaded.mounts.len(), 1);
        assert_eq!(loaded.mounts[0].label, "站点/文档库");
        assert_eq!(loaded.mounts[0].drive_letter.as_deref(), Some("Z"));
        assert!(loaded.mounts[0].auto_mount);
        assert_eq!(loaded.gateway_password, config.gateway_password);
    }

    // Feature: webdav-mount, Property: auto_mount flag survives the upgrade —
    // configs written before the field existed load with auto_mount=false
    #[test]
    fn legacy_mount_config_loads_with_auto_mount_default() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(MOUNTS_FILE_NAME),
            r#"{"mounts":[{"mountId":"abc123","cloudEnv":"china","homeAccountId":"acc","driveId":"drive","rootItemId":"","label":"库","driveLetter":"Z"}],"gatewayPassword":"pw"}"#,
        )
        .unwrap();
        let store = MountStore::new(dir.path());
        let config = store.load();
        assert_eq!(config.mounts.len(), 1);
        assert!(!config.mounts[0].auto_mount);
    }

    #[test]
    fn generated_passwords_are_unique_and_hex() {
        let a = generate_password();
        let b = generate_password();
        assert_ne!(a, b);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn mount_id_validation_accepts_url_safe_names() {
        assert!(validate_mount_id("abc123").is_ok());
        assert!(validate_mount_id("My-Drive_01").is_ok());
        assert!(validate_mount_id(&"a".repeat(MOUNT_ID_MAX_LEN)).is_ok());
        // Same shape as the random 12-hex-char ids the manager generates.
        assert!(validate_mount_id("0a1b2c3d4e5f").is_ok());
    }

    #[test]
    fn mount_id_validation_rejects_unsafe_names() {
        assert!(validate_mount_id("").is_err());
        assert!(validate_mount_id(&"a".repeat(MOUNT_ID_MAX_LEN + 1)).is_err());
        // CJK, spaces and path/host syntax must all fail.
        assert!(validate_mount_id("文档库").is_err());
        assert!(validate_mount_id("my drive").is_err());
        assert!(validate_mount_id("a/b").is_err());
        assert!(validate_mount_id("..").is_err());
        assert!(validate_mount_id("a:b").is_err());
    }
}
