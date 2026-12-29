# Security design

To report a vulnerability, see the [security policy](../SECURITY.md).

## In place

- **Untrusted text in pages:** Vue escapes values it renders. Page data embedded in HTML is escaped so that it can't end its script tag.
- **Browser protections:** a content security policy that blocks inline scripts, plus headers against framing and content sniffing.
- **Containers:** the server runs as a non-root user with a read-only file system, no Linux capabilities and no shell. PostgreSQL is not published to the host.
- **Secrets:** the database URL is hidden from command help and left out of error messages.
- **Rust:** `unsafe` code is forbidden in this workspace.

- **Passwords:** hashed with Argon2id. Login allows 10 attempts per email and address in 15 minutes, and doesn't reveal whether an account exists.
- **Sessions:** random tokens in `HttpOnly`, `SameSite=Lax` cookies, stored only as hashes. Cookies are also limited to HTTPS when `SUZZAI_PUBLIC_URL` uses it.
- **Requests from other sites:** anything that changes data is refused unless the browser says it came from suzzai itself.
- **Tenant isolation:** see [Access](ARCHITECTURE.md#access). Tests try every organization action as an outsider, both directly and with another organization's IDs.
- **SDK keys:** 192 random bits, shown once, stored only as hashes, and revocable. To rotate a key, create a new one, switch to it and revoke the old one.
- **Receiving events:** the key alone decides which environment an event belongs to. Size, rate and field limits apply, and unknown fields are dropped.
- **Redaction:** SDKs remove passwords, tokens, keys and card numbers before sending, and the server repeats it before storing. Shared test cases keep them in step.
- **SDKs:** they never throw into the application, hold a limited number of events, use timeouts, and don't follow redirects, which could leak the key.
- **Retention:** events are deleted after 30 days unless configured otherwise.
- **Audit log:** changes to organizations, members, invitations, applications, keys and incidents are recorded in the same transaction as the change.

## Required before the related feature ships

| Feature | Requirement |
|---|---|
| Provider credentials | Encrypted at rest, never returned by the API or logged |
| AI investigation | Telemetry treated as untrusted data; output validated; no tools that change anything |
| Custom AI endpoints | Private network addresses blocked when hosted; allowed when self-hosted so that Ollama works |

## Known gaps

- Redaction recognizes patterns, so it can miss a secret in an unusual form or a name the rules don't know. Personal data in error messages, such as email addresses, is not removed.
- Requests with a wrong SDK key are not limited per address. Add that in the reverse proxy if suzzai is public.
- There is no TLS termination. Put a reverse proxy in front before exposing suzzai beyond your machine.
- Email addresses aren't verified, and there is no "forgot password" email. An administrator can run `suzzai reset-password`.
- The registration form reveals whether an email address already has an account.
- With `SUZZAI_REGISTRATION=open`, account creation has no rate limit. Add one in the reverse proxy before using it in public.
- Behind a reverse proxy, login limits count per email address only, because suzzai sees the proxy's address. Someone could therefore lock a person out for 15 minutes at a time.
- The status page is public. It shows the version and whether the database works.
