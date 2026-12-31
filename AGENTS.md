# Working on bd-portal

Provide the XDG Settings and FileChooser portals.

Follow the [shared rules](../baby-dragon/AGENTS.md). [HANDOFF.md](HANDOFF.md) says what is true now.

**Start in** [docs/architecture.md](docs/architecture.md).

**Rules here**

- Run only in explicitly isolated Baby Dragon sessions. Never register or replace host portals.
- Read-only settings and deliberately reviewed paths only. No silent grants, file writes or fake ScreenCast nodes.
- No unsafe code.
