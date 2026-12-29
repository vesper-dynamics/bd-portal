# ScreenCast transport milestone (not advertised)

The private portal backend still does **not** expose
`org.freedesktop.impl.portal.ScreenCast`. There is now a real, executable
development transport proof:

```sh
./scripts/screencast-smoke
```

The script builds the sibling-compatible Wayland capture example, creates fresh
user/mount/network/PID namespaces with a private tmpfs /tmp, disposable
HOME/XDG, a fresh session D-Bus and private PipeWire runtime, starts a virtual
KWin and a nested Baby Dragon compositor, then starts only WirePlumber's
**policy** profile. No host PipeWire, system D-Bus, physical display, hardware
audio/camera monitors, permissions or portal installations are used. It
requires the usual virtual compositor dependencies and `foot`,
`pipewire`, `wireplumber`, `pw-dump`, `gst-launch-1.0` with raw video and
PipeWire plugins, and Python 3. These are development transport requirements,
not new runtime requirements for the normal portal backend.

## Actual data path and consent fixture

* A synthetic terminal displays a deliberately chosen red or blue fullscreen
  background in the private compositor. No user content is present.
* `screencast-fixture.py` displays an exact synthetic output/size/cursor review.
  Only the exact one-use ALLOW line from the fixture supervisor starts a
  producer; wrong-target consent, denial, cancellation, and missing approval
  create no node. The fixture never asks for real desktop access.
* `private-capture --raw-fixture` captures the private compositor's actual
  one-output Wayland screencopy raster (cursor hidden), validates geometry,
  returns exactly one 1280×800 RGBA frame through an anonymous pipe, and
  writes no image file. A display/geometry mismatch, capture failure or
  refusal terminates the fixture rather than substituting frames.
* A bounded, foreground supervisor pipes one frame at a time into
  GStreamer's raw video parser and PipeWire sink in **provide** mode, creating
  a real Video/Source node on that private PipeWire server. No audio, fake
  node, generated color source or network stream is substituted.
* The independent consumer connects to the same real node, receives four
  buffers per sample, checks exact byte counts and verifies two different
  observed raster colors (including node ID + serial continuity). No
  screenshots or received frames are saved.
* A revoke command, approval channel EOF, SIGTERM/INT, capture or process
  failure, backpressure timeout or 30-second lifetime cap ends the transport.
  The test verifies explicit revoke and active approver EOF actually remove
  the node. No approval survives a session.

The fixture starts and controls children only inside the disposable namespace.
The transport processes and app-level consent are currently a test harness,
**not a public portal or production permission boundary**. The fixture uses
an independently private PipeWire graph; clients in that graph can discover
the source. It does not yet implement a requester-specific restricted remote
file descriptor.

## Before enabling the real ScreenCast interface

1. Export Request and Session objects with exact unique gateway owner, bounded
   lifetime, and distinct CreateSession, SelectSources and Start steps.
   Track the initiating application and source selection, not merely the
   cooperative gateway.
2. Obtain explicit native GPUI per-session consent for the exact output/window
   and cursor mode with a persistent visible sharing indicator and stop action.
   Cancel/close, owner loss and lock must invalidate all related access.
3. Add a compositor-mediated capture capability tied to that approved source
   and session, including denial while locked and atomic stop on lock/source
   loss. The current general opt-in one-shot wlr-screencopy protocol is not
   sufficient authorization for ordinary applications. Handle output resize,
   transform, damage, refresh and cursor negotiation without retaining stale
   frames; never inspect the host scene.
4. Convert the demonstrated video transport to a long-lived native capture
   adapter with negotiated format/stride, bounded frame lifetime and
   production teardown. Grant an application a restricted PipeWire remote
   containing only the approved node through the actual portal frontend;
   ordinary applications must not discover/access other sharing sessions.
5. Verify protocol request/session lifetime, actual buffers and permission
   isolation across independent clients, revoke/cancel/lock/owner loss,
   resize and backend failure, then review in an isolated VM. Only then
   advertise ScreenCast and test real applications such as browsers.

The GStreamer PipeWire plugin in this development environment reports an
occasional caps assertion during initial negotiation; the proof still checks
actual received frame bytes, not only process exit status or node existence.
The experimental transport is not a claim of browser screen-sharing readiness.
