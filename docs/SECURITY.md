# Security design

To report a vulnerability, see the [security policy](../SECURITY.md).

## In place

- **Untrusted text in pages:** Vue escapes values it renders. Page data embedded in HTML is escaped so that it can't end its script tag.
- **Browser protections:** a content security policy that blocks inline scripts, plus headers against framing and content sniffing.
- **Containers:** the server runs as a non-root user with a read-only file system, no Linux capabilities and no shell. PostgreSQL is not published to the host.
- **Secrets:** the database URL is hidden from command help and left out of error messages.
- **Rust:** `unsafe` code is forbidden in this workspace.

## Required before the related feature ships

| Feature | Requirement |
|---|---|
| Accounts | Argon2id password hashes, secure cookies, CSRF protection, login rate limits |
| Every tenant resource | Access checked through the signed-in user's organization, with tests across tenants |
| SDK keys | Only hashes stored, shown once, can be revoked and rotated |
| Ingestion | Environment taken from the key and never from the body; size and rate limits; second redaction pass |
| Provider credentials | Encrypted at rest, never returned by the API or logged |
| AI investigation | Telemetry treated as untrusted data; output validated; no tools that change anything |
| Custom AI endpoints | Private network addresses blocked when hosted; allowed when self-hosted so that Ollama works |

## Known gaps

- There is no TLS termination. Put a reverse proxy in front before exposing suzzai beyond your machine.
- There is no sign-in yet, so anyone who can reach the server can see the status page.
