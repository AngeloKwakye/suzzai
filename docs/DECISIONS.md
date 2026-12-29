# Architecture decisions

Newest last. Add a new entry instead of rewriting an old one.

## 1. Rust for the server

**Decision:** Write the server in Rust with Axum and SQLx instead of Laravel.

**Why:** Self-hosting becomes one small binary with low memory use.

**Cost:** Laravel's ready-made sign-in, mail and queue features have to be assembled from libraries.

## 2. SDKs in their own languages

**Decision:** Write the Node.js SDK in TypeScript and the Laravel SDK in PHP.

**Why:** A shared Rust core would need prebuilt binaries for every platform, and a PHP extension that many hosts don't allow.

## 3. PostgreSQL as the job queue

**Decision:** Keep background jobs in PostgreSQL and leave Redis out of V1.

**Why:** An event and its job can be saved in one transaction, and there is one less service to run.

**Revisit when:** load tests show that the queue limits throughput.

## 4. Inertia for the dashboard

**Decision:** Build dashboard pages with Inertia v3. `/api/v1` serves SDKs and health checks. A public REST API for dashboard data waits until something other than the dashboard needs it.

**Why:** Pages receive their data straight from Rust handlers, so there is no second API or client-side router to maintain.

**Details:** The server uses its own small adapter (`inertia.rs`). The `axum-inertia` 0.10 crate panics if props fail to serialize and leaves HTML escaping to the caller, which is risky for a product that displays untrusted telemetry. Server-side rendering is not used, because it would require Node.js in production.

## 5. vael-ui for the interface

**Decision:** Use vael-ui, in its regular Vue build, for all interface components.

**Why:** One consistent and accessible component set. Its Vapor build is not used because it needs a prerelease version of Vue.

**Risk:** vael-ui is still at 0.x, so upgrades may contain breaking changes.

## 6. MIT license and open core

**Decision:** License the whole repository under MIT and ask for no contributor agreement. Keep paid code in a separate private repository. See [EDITIONS.md](EDITIONS.md).

**Why:** Contributing should be as easy as it is for projects like Vue. MIT also allows the paid editions to include contributed code without extra paperwork.

**Cost:** Someone else may offer suzzai as a closed hosted service. AGPL would discourage that, but the paid editions would then need a signed agreement from every contributor.

## 7. Event identity and investigation status

**Decision:** Leave `project_id` out of events, and track the AI investigation's progress separately from the incident's status.

**Why:** The API key already identifies the environment, and a body field could contradict it. An engineer can acknowledge an incident while the AI is still investigating, which one combined status can't express.
