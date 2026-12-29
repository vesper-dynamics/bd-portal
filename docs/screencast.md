# ScreenCast is not advertised

Before adding org.freedesktop.impl.portal.ScreenCast to the descriptor:

1. Export Request and Session objects with unique gateway owner, bounded
   lifetime, and distinct CreateSession, SelectSources and Start steps.
2. Obtain explicit per-session consent for the exact output/window and
   cursor mode. Cancel and close invalidate all related access.
3. Implement compositor-selected real frame production, resize/failure
   handling and denial when locked; never inspect the host screen.
4. Implement genuine PipeWire video negotiation, node creation, bounded
   frame handoff and teardown on caller loss/revocation, and proper frontend
   PipeWire remote with only granted nodes.
5. Verify a synthetic pattern's real frames and node lifetime in isolated
   virtual compositor and private PipeWire server. Verify denied, cancelled
   and closed sessions cannot access frames or retain nodes.

No cached safe PipeWire Rust binding was available. A dummy node, standalone
audio node or fake frame stream would not verify this capability.
