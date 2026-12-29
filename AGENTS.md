# Work on bd-portal

Read [architecture](docs/architecture.md). Only run on explicitly isolated
Baby Dragon private sessions. Never register or replace host portals or
access physical displays. Read-only settings and deliberate reviewed paths
only; no silent grants, file writes, or fake ScreenCast nodes. Use synthetic
fixtures and isolated PID/network/mount namespaces. Keep modules focused,
no unsafe code, run ./scripts/check and private visual smoke, commit with
Agent and Requested-by trailers.
