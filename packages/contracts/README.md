# Event contract

What suzzai SDKs send, and what the server accepts. The [telemetry specification](../../docs/TELEMETRY_SPEC.md) explains how to send events.

| Path | Contents |
|---|---|
| `schemas/telemetry-event-v1.json` | JSON Schema for one event |
| `examples/valid`, `examples/invalid` | Events the server must accept and refuse |
| `redaction-cases.json` | Text and names that every implementation must redact in the same way |

The server's tests run against all of these, and each SDK's tests against the schema and the redaction cases. Change a rule here first, then in every implementation.
