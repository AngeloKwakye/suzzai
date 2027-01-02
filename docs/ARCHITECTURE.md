# Architecture

suzzai is a modular monolith: one Rust binary and PostgreSQL.

## What exists now

```text
Browser, SDKs ──► suzzai serve ──► PostgreSQL ◄── suzzai worker ──► AI provider, Slack, email (optional)
                   ├─ /         dashboard pages (Inertia)
                   ├─ /assets   dashboard files embedded in the binary
                   └─ /api/v1   receives events, reports health
```

| Path | Contents |
|---|---|
| `crates/suzzai-server` | HTTP server and the `suzzai` command. Also a library, so other binaries can extend it. |
| `crates/suzzai-core` | Domain rules: roles, input checks, tokens, password hashing, event format, redaction, grouping, incident rules, AI prompt and answer checks, what notifications say, encryption |
| `crates/suzzai-db` | Database access, migrations and the job queue |
| `crates/suzzai-providers` | Connections to AI providers, Slack and mail servers |
| `apps/dashboard` | Vue 3 dashboard using Inertia and vael-ui |
| `packages/` | Node.js and Laravel SDKs, and the event contract they share with the server |
| `examples/` | Applications that use the SDKs, and the end-to-end check |
| `deploy/` | Container images and the smoke test |

### Commands

| Command | Purpose |
|---|---|
| `suzzai serve` | Run the API and dashboard |
| `suzzai worker` | Process events, run AI investigations, send notifications and delete expired data |
| `suzzai migrate` | Apply database migrations and exit |
| `suzzai reset-password <email>` | Give a user a new random password and log them out everywhere |
| `suzzai healthcheck` | Succeed if the local server is ready |

Run `suzzai <command> --help` for the options and their environment variables.

### Events

1. `ingest.rs` looks up the key, checks the limits, and validates and redacts each event.
2. The event and a job to process it are saved in one transaction. The server responds only after that, so an accepted event can't be lost.
3. A worker claims the job with `FOR UPDATE SKIP LOCKED`, so any number of workers can share the queue. If a worker dies, its job becomes available again after 5 minutes.
4. The worker adds the event to its issue, and opens or reopens an incident if needed. The issue stays locked meanwhile, so several workers can't open two incidents for it. [Issues and incidents](INCIDENTS.md) explains the rules.
5. A job that fails is retried with growing waits, 10 times at most. Processing the same event twice has no further effect.

The [telemetry specification](TELEMETRY_SPEC.md) describes the API.

### AI investigations

1. When an incident opens or reopens, the worker saves an investigation and its job in the same transaction. A person can also ask for one.
2. Separate tasks in the worker carry out investigations, two at a time. A slow model therefore never holds up events.
3. `suzzai-db` collects what is known about the incident, and `suzzai-core` turns it into a prompt and a JSON schema for the answer.
4. `suzzai-providers` sends them: to Claude with Anthropic's SDK, and to others through OpenAI's chat completions API.
5. `suzzai-core` checks the answer and replaces the short names of the cited events with their real IDs. Only then is it saved and shown.

[AI investigation](AI_INVESTIGATION.md) describes the rules and limits. If you change the prompt, the data in it or the schema, increase `PROMPT_VERSION`, which is saved with every investigation.

### Notifications

1. When an incident opens or reopens, or an investigation finishes, a notification and its job are saved for each destination that wants to know. This happens in the same transaction, so none is lost or created twice.
2. Separate tasks in the worker send them, two at a time.
3. `suzzai-core` writes one neutral message (`report.rs`), and `suzzai-providers` lays it out for Slack or email. To add a channel, add a module under `notify/`, and extend `Address` and the `channel` columns.

[Notifications](NOTIFICATIONS.md) describes the rules.

### Dashboard pages

A Rust handler loads the data for a page and calls `inertia.render("PageName", props)`. That renders `apps/dashboard/src/pages/PageName.vue` with those props. The first visit returns HTML with the props embedded, and later visits return JSON. Sign-in and access checks therefore belong in the Rust handlers.

Forms post JSON. If the input is wrong, the handler returns `PageError::Invalid`, the browser is sent back, and the errors appear next to their fields. On the client, `useServerForm` handles this.

### Access

Handlers state who may use them through their arguments:

| Argument | Who gets through |
|---|---|
| `Viewer` | Anyone logged in |
| `InOrg` | Members of the organization in the URL. Others get "not found". |
| `ManagesOrg` | Its owners and admins |

`InOrg` provides a `Membership`, which every database function for an organization's data requires.

| | Owner | Admin | Member |
|---|---|---|---|
| View applications and members | Yes | Yes | Yes |
| View, handle and investigate incidents | Yes | Yes | Yes |
| Manage applications, environments and keys | Yes | Yes | No |
| Set up AI investigation and notifications | Yes | Yes | No |
| Invite, change and remove admins and members | Yes | Yes | No |
| Invite, change and remove owners | Yes | No | No |

### Health

- `GET /api/v1/health/live`: the process is running.
- `GET /api/v1/health/ready`: the database is reachable and has every migration this build needs. Otherwise returns 503 with the reason.
