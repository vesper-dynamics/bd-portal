//! The display that choosers open on.
use std::{
    fs,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
};

/// File choosers never fall back to an ordinary Wayland or X11 display.
pub(crate) fn check() -> Result<(), &'static str> {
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
