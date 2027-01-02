# bd-portal · handoff

Updated 2027-01-02.

## True now

- Provides Settings (palette and accent, live) and reviewed FileChooser dialogs.
- Works with the real xdg-desktop-portal frontend in a private session.
- bd-session starts it with the frontend and permission store. They outlive a crashed
  shell and never see its control token.

## Broken or untested

- Not registered in the live session.
- Dialogs have no parent window; custom choices are missing. Handing a chosen
  file to a sandboxed app is untested.
- No screen sharing, and none is advertised.

## Next

- Register it in the Baby Dragon session once approval is tested end to end.
