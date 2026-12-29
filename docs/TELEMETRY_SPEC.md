# Telemetry specification

How applications send events to suzzai. The SDKs do this for you. For other languages, use the API below.

The [JSON Schema](../packages/contracts/schemas/telemetry-event-v1.json) defines an event, and the [contract folder](../packages/contracts) has examples.

## Sending events

```sh
curl https://suzzai.example.com/api/v1/ingest/events \
  -H "Authorization: Bearer $SUZZAI_API_KEY" \
  -H "Content-Type: application/json" \
  -d '{
    "schema_version": "1.0",
    "event_id": "0b6f3f0e-3f0a-4c53-9d38-0a1b2c3d4e5f",
    "type": "exception",
    "severity": "error",
    "occurred_at": "2026-01-01T12:00:00Z",
    "service": { "name": "shop" },
    "sdk": { "name": "curl", "version": "1" },
    "exception": { "type": "Timeout", "message": "No answer from the bank" }
  }'
```

`POST /api/v1/ingest/batch` takes `{"events": [...]}` with up to 100 events. One request may hold 1 MB, and one event 256 KB.

| Status | Meaning | Send again? |
|---|---|---|
| 202 | Stored. The body gives the number `accepted`, the number of `duplicates`, and which events were `rejected` and why. | No |
| 400, 413, 422 | The request is malformed, too large or not a valid event | No |
| 401 | The key is wrong or revoked | No |
| 429 | Over the environment's limit, 1,000 events per minute by default | After `Retry-After` seconds |
| 503 | suzzai can't store events right now | Later, waiting longer each time |

In a batch, valid events are stored even if others are rejected.

## Rules

- The key decides the application and environment. Events don't name them.
- `event_id` is unique per event. Sending it twice stores it once, so repeating a request is safe.
- `occurred_at` is when it happened, in UTC. The server records its own receipt time separately.
- The server ignores fields it doesn't know and doesn't store them.
- A breaking change needs a new schema version.

## Event types

| Type | Needs | Used for |
|---|---|---|
| `exception` | `exception` | An error in the application |
| `job_failure` | `exception`, `job` | A background job that failed for good |
| `log` | `message` | A message sent by hand |

## Privacy

- SDKs remove passwords, tokens, keys and card numbers before sending, and the server does the same again before storing.
- Request bodies, headers, cookies and query strings are never collected, except the `X-Request-Id` header.
- Events are deleted after 30 days. `SUZZAI_EVENT_RETENTION_DAYS` changes that.

Redaction recognizes patterns, so it can miss a secret in an unusual form. The SDKs accept extra patterns.
