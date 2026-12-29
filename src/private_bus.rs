//! Accept only an explicit per-Baby-Dragon-session bus socket under the runtime
//! directory, never the ordinary user session bus. Same-UID cooperative boundary.
use std::{
    fs,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::{Path, PathBuf},
};

pub(crate) struct PrivateBus(String);
impl PrivateBus {
    pub(crate) fn environment() -> Result<Self, &'static str> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or("Missing runtime directory")?;
        let socket = std::env::var_os("BD_PRIVATE_BUS")
            .ok_or("Use the private-session launcher for services")?;
        let address =
            std::env::var("DBUS_SESSION_BUS_ADDRESS").map_err(|_| "Missing private session bus")?;
        Self::validate(Path::new(&runtime), Path::new(&socket), &address)
    }
    pub(crate) fn validate(
        runtime: &Path,
        socket: &Path,
        address: &str,
    ) -> Result<Self, &'static str> {
        if !runtime.is_absolute()
            || fs::canonicalize(runtime).ok().as_deref() != Some(runtime)
            || socket.file_name().is_none_or(|p| p != "bus")
        {
            return Err("Invalid private bus path");
        }
        let expected = format!("unix:path={}", socket.display());
        if address != expected {
            return Err("Private and actual session bus addresses differ");
        }
        let parent = socket.parent().ok_or("Missing private bus directory")?;
        if parent.parent() != Some(runtime)
            || !parent
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| {
                    n.strip_prefix("bd-session.").is_some_and(|s| {
                        s.len() >= 6 && s.bytes().all(|b| b.is_ascii_alphanumeric())
                    })
                })
        {
            return Err("Not a private Baby Dragon bus directory");
        }
        if expected.contains([',', ';', '%']) {
            return Err("Unsupported encoded bus path");
        }
        let runtime_meta = fs::metadata(runtime).map_err(|_| "Runtime directory unavailable")?;
        let parent_meta =
            fs::symlink_metadata(parent).map_err(|_| "Private bus directory unavailable")?;
        let socket_meta =
            fs::symlink_metadata(socket).map_err(|_| "Private bus socket unavailable")?;
        if !runtime_meta.is_dir()
            || runtime_meta.mode() & 0o077 != 0
            || !parent_meta.is_dir()
            || parent_meta.mode() & 0o777 != 0o700
            || parent_meta.uid() != runtime_meta.uid()
            || !socket_meta.file_type().is_socket()
            || socket_meta.uid() != parent_meta.uid()
            || fs::canonicalize(parent).ok() != Some(PathBuf::from(parent))
        {
            return Err("Private bus isolation checks failed");
        }
        Ok(Self(expected))
    }
    pub(crate) fn address(&self) -> &str {
        &self.0
    }
}

// File choosers never fall back to an ordinary Wayland or X11 display.
pub(crate) fn display() -> Result<(), &'static str> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or("Missing runtime dir")?;
    let name = std::env::var("WAYLAND_DISPLAY").map_err(|_| "Missing Baby Dragon display")?;
    if std::env::var_os("WAYLAND_SOCKET").is_some()
        || !name
            .strip_prefix("bd-dragon-")
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (1..=31).contains(&n))
    {
        return Err("Expected a private Baby Dragon display");
    }
    let path = Path::new(&runtime).join(name);
    let m = fs::symlink_metadata(path).map_err(|_| "Baby Dragon display unavailable")?;
    let parent = fs::metadata(runtime).map_err(|_| "Missing runtime directory")?;
    if !m.file_type().is_socket() || m.uid() != parent.uid() {
        return Err("Invalid Baby Dragon display socket");
    }
    Ok(())
}
