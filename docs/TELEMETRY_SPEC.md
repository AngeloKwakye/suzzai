# Telemetry specification

**Not implemented yet.** The versioned JSON Schema arrives in Milestone 2, in `packages/contracts`. These rules are already settled:

- The API key identifies the application and environment. Events carry no `project_id`.
- Each event has a unique `event_id`, and sending it twice stores it once.
- `occurred_at` comes from the SDK in UTC. The server records its own receipt time separately.
- SDKs redact before sending, and the server redacts again before storing.
- Request bodies, cookies, authorization headers and query strings are not captured by default.
- The first event types are `exception`, `log`, `http_request` and `job_failure`.
- A breaking change needs a new schema version.
