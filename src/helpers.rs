//! The freedesktop programs beside this backend. Each replaces this process, so
//! the session supervises and stops the program itself.
use bd_session::{environment::remove_secrets, private_bus::PrivateBus};
use std::{
    fs,
    os::unix::{fs::DirBuilderExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const STORE: &str = "/usr/lib/xdg-permission-store";
const STORE_NAME: &str = "org.freedesktop.impl.portal.PermissionStore";
const FRONTEND: &str = "/usr/lib/xdg-desktop-portal";
/// How long the two services that the frontend looks for may take.
const BESIDE: Duration = Duration::from_secs(10);

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Remember permissions for this session only. Returns only if it failed.
pub(crate) fn permission_store(bus: &PrivateBus) -> Result<()> {
    run(STORE, &folder(bus)?, &[])
}

/// Let apps reach this backend. Returns only if it failed.
pub(crate) fn frontend(bus: &PrivateBus) -> Result<()> {
    let folder = folder(bus)?;
    let portals = folder.join("portals");
    let choice = folder.join("config/xdg-desktop-portal");
    for folder in [&portals, &choice] {
        private().recursive(true).create(folder)?;
    }
    let portal = include_str!("../assets/babydragon.portal");
    fs::write(portals.join("babydragon.portal"), portal)?;
    let portal = include_str!("../assets/baby-dragon-portals.conf");
    fs::write(choice.join("portals.conf"), portal)?;
    // It looks for both only once, when it starts.
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async { tokio::time::timeout(BESIDE, appear(bus)).await })
        .map_err(|_| "The other portal services did not start")??;
    let portals = portals.as_os_str();
    run(FRONTEND, &folder, &[("XDG_DESKTOP_PORTAL_DIR", portals)])
}

async fn appear(bus: &PrivateBus) -> zbus::Result<()> {
    let bus = zbus::connection::Builder::address(bus.address())?
        .build()
        .await?;
    let names = zbus::fdo::DBusProxy::new(&bus).await?;
    for name in [crate::SERVICE, STORE_NAME] {
        while !names.name_has_owner(name.try_into()?).await? {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    Ok(())
}

fn private() -> fs::DirBuilder {
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    builder
}

/// A store for this session beside its bus, not the user's own portal settings.
fn folder(bus: &PrivateBus) -> Result<PathBuf> {
    let socket = Path::new(bus.address().trim_start_matches("unix:path="));
    let folder = socket.parent().ok_or("No session folder")?.join("portal");
    private().recursive(true).create(&folder)?;
    Ok(folder)
}

fn run(program: &str, folder: &Path, more: &[(&str, &std::ffi::OsStr)]) -> Result<()> {
    let mut command = Command::new(program);
    remove_secrets(&mut command);
    command
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .env("XDG_CURRENT_DESKTOP", "BabyDragon")
        .env("XDG_DATA_DIRS", "/usr/share")
        .env("GSETTINGS_BACKEND", "memory")
        // Neither needs the system's services, so neither can reach them.
        .env("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/dev/null")
        .envs(more.iter().copied());
    for (name, part) in [
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_CACHE_HOME", "cache"),
    ] {
        command.env(name, folder.join(part));
    }
    Err(format!("Could not start {program}: {}", command.exec()).into())
}
