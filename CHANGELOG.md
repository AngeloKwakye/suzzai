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
- An API that receives events, and `suzzai worker` to process them.
- Node.js SDK with Express support, and Laravel SDK. Neither is published yet.
- Pages that list an application's events and show their details.
- Events with the same cause are grouped into issues.
- Incidents that can be assigned, resolved and reopened, with a timeline.
- AI investigation of incidents with Anthropic, OpenAI or any OpenAI-compatible server, such as Ollama.
- `SUZZAI_ENCRYPTION_KEY`, needed to save API keys of AI providers and Slack webhooks.
- Notifications about incidents and finished investigations, by Slack and email.

### Changed

- The server and dashboard are now licensed under AGPL-3.0. `packages/` stays under MIT.
