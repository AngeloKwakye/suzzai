# Architecture

suzzai is a modular monolith: one Rust binary and PostgreSQL.

## What exists now

```text
Browser ──► suzzai serve ──► PostgreSQL
             ├─ /            dashboard pages (Inertia)
             ├─ /assets      dashboard files embedded in the binary
             └─ /api/v1      JSON API
```

| Path | Contents |
|---|---|
| `crates/suzzai-server` | HTTP server and the `suzzai` command. Also a library, so other binaries can extend it. |
| `crates/suzzai-db` | Database access and migrations |
| `apps/dashboard` | Vue 3 dashboard using Inertia and vael-ui |
| `packages/` | SDKs and the event contract (placeholders for now) |
| `deploy/` | Container images and the smoke test |

### Commands

| Command | Purpose |
|---|---|
| `suzzai serve` | Run the API and dashboard |
| `suzzai migrate` | Apply database migrations and exit |
| `suzzai healthcheck` | Succeed if the local server is ready |

Run `suzzai <command> --help` for the options and their environment variables.

### Dashboard pages

A Rust handler loads the data for a page and calls `inertia.render("PageName", props)`. That renders `apps/dashboard/src/pages/PageName.vue` with those props. The first visit returns HTML with the props embedded, and later visits return JSON. Sign-in and access checks therefore belong in the Rust handlers.

### Health

- `GET /api/v1/health/live`: the process is running.
- `GET /api/v1/health/ready`: the database is reachable and has every migration this build needs. Otherwise returns 503 with the reason.

## Planned for V1

```text
SDKs ──► suzzai serve ──► PostgreSQL (data and job queue) ──► suzzai worker
                                                              grouping, incidents,
                                                              AI, notifications
```

- `suzzai worker` runs background jobs from a PostgreSQL queue. An event and its job are saved in one transaction, so neither can be lost.
- `suzzai-core` will hold domain rules, and `suzzai-providers` the AI, Slack and email adapters. Each crate is added with its first real feature.
