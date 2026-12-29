# Development checkpoint

Native Settings and FileChooser implementation and Request.Close.
Five synthetic tests verify palette mapping, URI encoding, stale review,
new path selection without writing, filters/multiple/save candidates,
bounded listing and symlink refusal. Actual private D-Bus tests exercise
version, Read/ReadAll, unknown key, dark-to-light and accent SettingChanged.
Private virtual KWin / nested Baby Dragon compositor mapped the native
chooser, captured its initial consent dialog and observed one window
disappear on genuine gateway Request.Close. An unrelated sender could not
cancel. Response 1, no results, request unexported. No physical UI approval.

Parent integration also exercised the real installed xdg-desktop-portal
frontend using disposable private mount/net/PID namespace, descriptor and
preference fixture: actual Settings Read/ReadAll/SettingChanged and
OpenFile/Close mapped/cleaned up the chooser without granting a file. No
host registration or installation. Actual sandbox document export on
successful user approval remains untested. Unparented dialog and custom
choices remain limits. ScreenCast is not advertised; compositor frames,
consent and PipeWire transport remain future work.
