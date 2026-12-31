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

*Replaced by decision 8.*

**Decision:** License the whole repository under MIT and ask for no contributor agreement. Keep paid code in a separate private repository. See [EDITIONS.md](EDITIONS.md).

**Why:** Contributing should be as easy as it is for projects like Vue. MIT also allows the paid editions to include contributed code without extra paperwork.

**Cost:** Someone else may offer suzzai as a closed hosted service. AGPL would discourage that, but the paid editions would then need a signed agreement from every contributor.

## 7. Event identity and investigation status

**Decision:** Leave `project_id` out of events, and track the AI investigation's progress separately from the incident's status.

**Why:** The API key already identifies the environment, and a body field could contradict it. An engineer can acknowledge an incident while the AI is still investigating, which one combined status can't express.

## 8. AGPL license and open core

**Decision:** License the server and dashboard under AGPL-3.0, and `packages/` under MIT. Contributors still sign nothing. Paid features are separate programs that use the server's API. See [EDITIONS.md](EDITIONS.md).

**Why:** Community adoption and developer trust come first. AGPL keeps every hosted version open, and contributors know their work can't be closed.

**Cost:** Paid features can't be built into the server. Single sign-on, for example, needs an open extension point here and a separate service beside it.

## 9. Sessions in the database

**Decision:** Keep sessions in PostgreSQL and identify them with a random cookie, stored only as a hash. A session ends 14 days after its last use, and after 90 days at most.

**Why:** Logging out, changing a password or losing a device must end access at once. Self-contained tokens can't do that.

## 10. Tenant isolation

**Decision:** Load the organization from the URL through one check that requires membership. Database functions for an organization's data only accept the result of that check, and filter by it. Composite foreign keys stop rows from linking to another organization. PostgreSQL row-level security is not used for now.

**Why:** Forgetting the check doesn't compile, so mistakes are hard to make. Row-level security would add a second layer, but it needs per-request database settings and separate roles.

**Revisit when:** preparing the hosted version.

## 11. Invitation links instead of email

**Decision:** Show the inviter a link to pass on. It works once, for 7 days, for one email address.

**Why:** The server can't send email until the notifications milestone. New installations also need a way to add people without a mail server.

**Cost:** Email addresses aren't verified, so an account doesn't prove that someone owns its address.

## 12. Job queue in PostgreSQL

**Decision:** Keep background jobs in a PostgreSQL table. A separate `suzzai worker` process runs them.

**Why:** An event and its job are saved together or not at all, which a separate queue can't promise. There is also no extra service to run.

**Cost:** Workers check for jobs every second, and very high volumes would need something else.

## 13. One set of redaction rules

**Decision:** The server and every SDK apply the same redaction patterns, tested against one file in `packages/contracts`. Text that can't be checked is not sent.

**Why:** Secrets should never leave the application, but an SDK may be old or misconfigured, so the server can't rely on it.

**Cost:** A change must be made in three languages.

## 14. The Laravel SDK sends directly

**Decision:** Send events after the response or between jobs, not through the application's own queue.

**Why:** The queue may be what is broken, and queued events would mix with the application's jobs.

**Cost:** If suzzai is unreachable, events from normal web requests are lost.

## 15. Grouping by message and code location

**Decision:** Group exceptions by type, message without its variable parts, and the first stack frame in the application's own code. The rules have a version, which is part of the result.

**Why:** Line numbers and folders change with every release, and the same function may be reached in many ways, so using more of the stack trace would split one problem into many. Using the location alone would merge different problems in the same function.

**Cost:** Unusual messages may still split or merge. Changing the rules starts new issues.

## 16. When incidents open and reopen

**Decision:** Errors and critical events open an incident, and warnings don't. A problem that returns within 7 days of its resolution reopens the same incident, and a later one opens a new incident. An issue has at most one unresolved incident, which the database enforces.

**Why:** Reopening keeps the history of a failed fix together. After a longer time it is probably a new situation with its own timeline.

**Details:** The server's receipt time decides, because clocks on other machines can be wrong.

## 17. Two ways to reach AI models

**Decision:** Use Anthropic's Rust SDK for Claude, and one small adapter for OpenAI and every server that copies its chat completions API.

**Why:** Two adapters cover hosted and local models. Claude gets its own because its structured output and handling of declined requests differ.

**Cost:** Features that only one other provider offers are not used.

## 18. One question instead of an agent

**Decision:** Send the model one request with everything suzzai knows, and accept only an answer in a fixed format. The model gets no tools.

**Why:** Costs stay predictable, text from attackers can't trigger actions, and small local models can take part.

**Cost:** The model can't look for more data, such as source code.

**Revisit when:** suzzai connects to GitHub or GitLab.

## 19. Evidence is required

**Decision:** Label the events in a prompt `E1`, `E2` and so on, and reject an answer that cites none of them.

**Why:** Engineers need to check a claim, and models copy short labels more reliably than UUIDs.

**Cost:** An otherwise useful answer without evidence is thrown away.

## 20. The encryption key comes from the environment

**Decision:** Encrypt API keys with a key from `SUZZAI_ENCRYPTION_KEY`, instead of creating one and saving it in the database.

**Why:** A copy of the database alone must not reveal the API keys.

**Cost:** One more setting to create and back up. suzzai starts without it, but then can't save API keys.

## 21. A destination holds its own rules

**Decision:** Store a Slack channel or email address together with the rules for what it hears about, instead of keeping connections and rules apart.

**Why:** "Tell this channel about these incidents" is one thought, and one form. Most teams need only a few.

**Cost:** Two sets of rules for one channel need two destinations.

**Revisit when:** rules need escalation or quiet hours.

## 22. Webhooks for Slack, one mail server for everyone

**Decision:** Post to Slack through incoming webhooks. Send email through one SMTP server that the operator sets up.

**Why:** Both work on any installation without registering an app with us. Accepting mail servers in the dashboard would let people make suzzai connect to private addresses.

**Cost:** Slack messages can't be updated and have no working buttons. All organizations share one sender.
