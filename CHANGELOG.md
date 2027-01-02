# Changelog

## 0.5.1
- Started by bd-session, which waits until the backend is ready and restarts it.
- `--permission-store` and `--frontend` start the system helpers with their state
  kept inside the private session.
- The check of the private bus moved to bd-session.

## 0.5.0
- Private Settings appearance Read/ReadAll/SettingChanged.
- Reviewed file/folder chooser and save target selection without writing,
  request owner and cancellation lifecycle.
- Private D-Bus and nested Wayland fixture; no host registration or ScreenCast.
