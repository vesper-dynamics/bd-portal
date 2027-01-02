# bd-portal

<img align="right" src="assets/repo-mark.svg" width="96" height="96" alt="Baby Dragon access portal">

Opt-in native FreeDesktop portal backend for Baby Dragon's **private session**.
Exposes shared appearance and an explicit native GPUI file chooser while
keeping the running host desktop and its portals untouched.

## Build and test

    cargo build --locked
    ./scripts/check
    ./scripts/visual-smoke

Keep the pinned sibling projects available. The visual smoke requires a built
nested compositor and virtual KWin. It uses disposable HOME/XDG, private
mount/network/PID namespaces, and a fresh private D-Bus session.

A Baby Dragon session starts it with `bd-session … --portal-program
xdg-desktop-portal-babydragon`; `baby-dragon/scripts/nested-desktop` does so.
Execute xdg-desktop-portal-babydragon --private-bus **only inside** such a
session. Without its matching
private runtime directory and bus socket, startup is refused. File dialogs
also require a selected bd-dragon-1..31 Wayland display, never host X11.

The service owns org.freedesktop.impl.portal.desktop.babydragon on that
private bus, at /org/freedesktop/portal/desktop.

- **Settings**: Read, ReadAll, SettingChanged, version 2; color scheme and
  sRGB accent from the actual GPUI palette using bd-theme's shared settings.
- **FileChooser**: OpenFile, including single/multiple files or folders;
  SaveFile with explicit overwrite review; SaveFiles for distinct new files.
  Suggested paths are not enumerated until the user chooses Browse, and no
  content is opened or written. Review, then Allow selected paths.
- **Request**: only the owning portal gateway can close its exported request;
  the chooser dies and the method returns cancellation. No automatic approvals.
- **ScreenCast**: **not advertised**. A real synthetic compositor-to-PipeWire
  transport proof (`./scripts/screencast-smoke`) is available in a disposable
  private session. App-specific portal authorization, secure source binding,
  native consent and revocation integration remain required. See the
  [consent/transport boundary](docs/screencast.md).

The [.portal descriptor](assets/babydragon.portal) and
[private portal preference fixture](assets/baby-dragon-portals.conf) are
development assets, not system installation advice. No autostart,
service registration, real screen capture, or host portal replacement.

See [architecture](docs/architecture.md), [handoff](HANDOFF.md) and
[Baby Dragon](https://github.com/vesper-dynamics/baby-dragon).
