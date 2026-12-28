//! GVfs handles authentication in the user's desktop session. Neither the
//! DAV URI nor a child process command line ever contains the password.
use crate::webdav::mounts::{validate_mount_id, GATEWAY_USERNAME};
use gio::glib::{self, MainContext};
use gio::prelude::*;
use gio::{File, Mount, MountOperation, MountOperationResult, PasswordSave};
use std::cell::Cell;

fn endpoint(port: u16, id: &str) -> Result<File, String> {
    validate_mount_id(id).map_err(|_| "invalid_mount_id".to_string())?;
    Ok(File::for_uri(&format!(
        "dav://{GATEWAY_USERNAME}@127.0.0.1:{port}/m/{id}/"
    )))
}

fn matches_root(uri: &str, port: u16, id: &str) -> bool {
    let Ok(root) = url::Url::parse(uri) else {
        return false;
    };
    root.scheme() == "dav"
        && matches!(root.username(), "" | GATEWAY_USERNAME)
        && root.host_str() == Some("127.0.0.1")
        && root.port() == Some(port)
        && root.path().trim_end_matches('/') == format!("/m/{id}")
}

fn find(port: u16, id: &str) -> Option<Mount> {
    // An enclosing mount can also be an ancestor. Never detach that volume.
    let mount = endpoint(port, id)
        .ok()?
        .find_enclosing_mount(gio::Cancellable::NONE)
        .ok()?;
    matches_root(&mount.root().uri(), port, id).then_some(mount)
}

pub(super) fn is_mounted(port: u16, id: &str) -> bool {
    find(port, id).is_some()
}

fn failure(error: glib::Error) -> String {
    if error.matches(gio::IOErrorEnum::NotSupported) {
        "gvfs_unavailable".into()
    } else if error.matches(gio::IOErrorEnum::PermissionDenied) {
        "invalid_credentials".into()
    } else {
        log::warn!("[webdav] GIO operation failed: {error}");
        "gvfs_failed".into()
    }
}

pub(super) fn mount(port: u16, id: &str, user: &str, password: &str) -> Result<String, String> {
    let file = endpoint(port, id)?;
    let operation = MountOperation::new();
    let (user, password) = (user.to_owned(), password.to_owned());
    let attempted = Cell::new(false);
    // GVfs can leave default-domain unset. The typed GIO 0.18 signal
    // adapter assumes a non-null string, so read only the operation.
    operation.connect_local("ask-password", false, move |args| {
        let op = args[0].get::<MountOperation>().ok()?;
        if attempted.replace(true) {
            op.reply(MountOperationResult::Aborted);
            return None;
        }
        op.set_username(Some(&user));
        op.set_password(Some(&password));
        op.set_password_save(PasswordSave::Never);
        op.reply(MountOperationResult::Handled);
        None
    });

    // Use a private GLib context on a blocking worker, never the GTK UI loop.
    let result = MainContext::new()
        .block_on(file.mount_enclosing_volume_future(gio::MountMountFlags::NONE, Some(&operation)));
    if let Err(error) = result {
        if !error.matches(gio::IOErrorEnum::AlreadyMounted) {
            return Err(failure(error));
        }
    }
    find(port, id)
        .map(|mount| mount.root().uri().to_string())
        .ok_or_else(|| "gvfs_failed".into())
}

pub(super) fn unmount(port: u16, id: &str) -> Result<(), String> {
    let mount = find(port, id).ok_or("mount_not_found")?;
    MainContext::new()
        .block_on(
            mount.unmount_with_operation_future(gio::MountUnmountFlags::NONE, MountOperation::NONE),
        )
        .map_err(failure)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_exact_dav_root_is_a_match() {
        assert!(matches_root(
            "dav://shareonelist@127.0.0.1:3980/m/work/",
            3980,
            "work"
        ));
        assert!(matches_root("dav://127.0.0.1:3980/m/work", 3980, "work"));
        for uri in [
            "dav://127.0.0.1:3980/m/work2",
            "dav://127.0.0.1:3980/m/",
            "dav://other@127.0.0.1:3980/m/work",
            "dav://127.0.0.1:3981/m/work",
            "dav://example.org:3980/m/work",
            "file:///m/work",
        ] {
            assert!(!matches_root(uri, 3980, "work"));
        }
        assert!(endpoint(3980, "../work").is_err());
    }
}
