# Changelog

This project follows [Semantic Versioning](https://semver.org).

## Unreleased

### Added

- Rust server with health endpoints, database migrations and an embedded dashboard.
- Self-hosted Docker Compose deployment.
- Accounts, organizations with owner, admin and member roles, and invitation links.
- Applications, environments and SDK keys that can be revoked.
- An audit log of changes to organizations. It has no page yet.
- `suzzai reset-password` command.

### Changed

- The server and dashboard are now licensed under AGPL-3.0. `packages/` stays under MIT.
