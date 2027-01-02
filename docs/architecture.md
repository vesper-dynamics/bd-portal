# Ownership and protocol

This development backend uses the installed FreeDesktop interface definitions:
org.freedesktop.impl.portal.Settings.xml, FileChooser.xml, and Request.xml
(from xdg-desktop-portal). The frontend remains responsible for sandbox
document exports and public org.freedesktop.portal.Desktop request objects.
The backend never registers that public name. It exports only its own impl
name on the explicitly selected Baby Dragon private bus.

* **Lifecycle**: bd-session starts, restarts and stops the backend and, through
  `--permission-store` and `--frontend`, the two system helpers. The backend
  reports ready once it owns its name. Helper state stays in the private bus folder.
* **Private bus guard** (`bd_session::private_bus`): canonical private runtime, exact socket within an
  owned 0700 bd-session directory, and the bus address must exactly match
  BD_PRIVATE_BUS. Same-user cooperative isolation, not a sandbox against
  malicious processes with the same UID.
* **Settings**: read ThemeStore only; Vesper is the existing default when
  no theme has been chosen. Map actual desktop canvas lightness and accent
  sRGB. Poll bounded settings, retain last good palette on invalid read,
  signal only changed keys. Unsupported settings return errors or are omitted.
* **Gateway**: authenticate FileChooser call against the unique owner of
  org.freedesktop.portal.Desktop, export Request at the exact request path,
  one outstanding chooser. Close by the same unique sender closes, kills
  and reaps the child. Reject other senders, duplicate/invalid handles, stop
  on owner loss, session shutdown or 5-minute timeout.
* **Chooser**: child uses shared bd-gui controls and theme, typed GPUI path
  field, bounded directory listing (4096 entries), file names only, no
  contents. bd-search matches names. Explicit browse, review exact paths,
  then Allow. IPC is bounded JSON over private child pipes. Cap 64 choices
  and 4096 path bytes, percent-encode URI bytes, reject symlinks, special
  files and unsafe labels. Revalidate identity before approval and upon
  returning. No protection against malicious racing processes after review.
* **Options**: single/multiple files/folders, suggested absolute folder/
  current filename, save list and wildcard/MIME-extension filters. MIME
  filters use installed shared-mime-info extension patterns, never sniff
  content. Custom nonempty choices, unknown options, and non-UTF-8
  suggestions fail closed. Does not parent an arbitrary foreign window
  or honor alternate mnemonic Accept labels; the dialog labels the grant.

No ScreenCast, Screenshot, RemoteDesktop or other capabilities appear in
the descriptor. No system installation or activation files.
