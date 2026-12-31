/**
 * Checks a new suzzai installation from start to finish: creates an account
 * and SDK keys, makes the example applications fail, and checks the events and incidents that result.
 *
 *   node examples/verify.mjs http://localhost:18080 express laravel
 *
 * Set MAIL_PORT if the installation sends email to that port on this machine.
 *
 * It creates the first account, so never point it at an installation in use.
 */
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomBytes, randomUUID } from "node:crypto";
import { createServer } from "node:http";
import { createServer as createTcpServer } from "node:net";
import { fileURLToPath } from "node:url";
import { setTimeout as sleep } from "node:timers/promises";

const [base, ...names] = process.argv.slice(2);
assert(base, "Say where suzzai runs, for example http://localhost:18080");

const examples = {
  express: {
    framework: "node",
    port: 18081,
    command: ["node", ["server.js"]],
    paths: ["/payments/42"],
    expected: ["Error: Could not reach postgres://shop:[redacted]@db/shop"],
  },
  laravel: {
    framework: "laravel",
    port: 18082,
    command: ["php", ["-S", "127.0.0.1:18082", "-t", "public"]],
    paths: ["/payments/42", "/receipts/42"],
    expected: [
      "RuntimeException: Could not reach postgres://shop:[redacted]@db/shop",
      "RuntimeException: No answer for 42, api_key=[redacted]",
    ],
  },
};

const cookies = new Map();
let version = "";

/** Does what the dashboard does in a browser. */
async function visit(path, body, method = body ? "POST" : "GET") {
  const response = await fetch(base + path, {
    method,
    redirect: "manual",
    headers: {
      "content-type": "application/json",
      "sec-fetch-site": "same-origin",
      "x-inertia": "true",
      "x-inertia-version": version,
      cookie: [...cookies].map((cookie) => cookie.join("=")).join("; "),
    },
    ...(body ? { body: JSON.stringify(body) } : {}),
  });
  for (const cookie of response.headers.getSetCookie()) {
    const [, name, value] = /^([^=]+)=([^;]*)/.exec(cookie);
    cookies.set(name, value);
  }
  const location = response.headers.get("location");
  if (location) return { location };
  assert(response.ok, `${path} responded with status ${response.status}`);
  return response.json();
}

async function waitFor(what, check) {
  for (const deadline = Date.now() + 15_000; Date.now() < deadline;) {
    const result = await check().catch(() => undefined);
    if (result) return result;
    await sleep(200);
  }
  throw new Error(`Timed out waiting for ${what}`);
}

/** Creates an application, and returns its page and an SDK key. */
async function createApplication(organization, name, framework) {
  const { location } = await visit(organization, { name, framework });
  const { props } = await visit(location);
  const keys = `${location}/environments/${props.environments[0].id}/keys`;
  const { flash } = await visit(keys, { name: "verify" });
  return { location, apiKey: flash.apiKey };
}

/** Waits until the worker has processed events, and returns their titles. */
async function processedEvents(application, count) {
  await waitFor("the worker", async () => {
    const { props } = await visit(application);
    return props.environments[0].last_event_at;
  });
  return waitFor(`${count} event(s)`, async () => {
    const { props } = await visit(`${application}/events`);
    return props.events.length >= count && props.events;
  });
}

/** Waits until an application's unresolved incidents look as expected. */
function incidentsOf(organization, application, isExpected) {
  return waitFor(`the incidents of ${application}`, async () => {
    const { props } = await visit(`${organization}/incidents?q=${application}`);
    const { incidents } = props;
    return incidents.length > 0 && isExpected(incidents) && incidents;
  });
}

/** Sends an event without an SDK. */
async function send(apiKey, event) {
  const response = await fetch(`${base}/api/v1/ingest/events`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${apiKey}`,
      "content-type": "application/json",
    },
    body: JSON.stringify({
      schema_version: "1.0",
      event_id: randomUUID(),
      type: "log",
      occurred_at: new Date().toISOString(),
      service: { name: "verify" },
      sdk: { name: "verify", version: "1" },
      ...event,
    }),
  });
  assert.equal(response.status, 202);
}

async function verifyIngestion(organization) {
  const { location, apiKey } = await createApplication(
    organization,
    "Plain HTTP",
    "other",
  );
  await send(apiKey, {
    severity: "info",
    message: "password=not-a-real-password",
  });
  const [event] = await processedEvents(location, 1);
  assert.equal(event.title, "password=[redacted]");
}

/** Checks AI investigation with a stand-in for the model. */
async function verifyInvestigation(organization) {
  const key = randomBytes(16).toString("hex");
  const requests = [];
  const model = createServer(async (request, response) => {
    let body = "";
    for await (const chunk of request) body += chunk;
    requests.push({ authorization: request.headers.authorization, body });
    const answer = {
      summary: "Verified",
      severity: "low",
      probable_cause: { description: "A test", confidence: 1 },
      evidence: [{ event_id: "E1", explanation: "It says so" }],
      affected_components: [],
      recommended_actions: [],
      limitations: [],
    };
    const message = { content: JSON.stringify(answer) };
    response.setHeader("content-type", "application/json");
    response.end(
      JSON.stringify({ choices: [{ message, finish_reason: "stop" }] }),
    );
  });
  // The worker runs in a container, so it can't reach 127.0.0.1.
  await new Promise((resolve) => model.listen(0, "0.0.0.0", resolve));
  try {
    const { location } = await visit(`${organization}/ai`, {
      provider: "openai_compatible",
      model: "stand-in",
      base_url: `http://host.docker.internal:${model.address().port}/v1`,
      api_key: key,
      automatic: true,
      daily_limit: 5,
    });
    assert.equal(location, `${organization}/ai`);
    const name = "Investigated";
    const application = await createApplication(organization, name, "other");
    await send(application.apiKey, {
      severity: "error",
      message: "Broken, password=not-a-real-password",
    });
    const [{ id }] = await incidentsOf(organization, name, () => true);
    const { result, available_events } = await waitFor(
      "the investigation",
      async () => {
        const { props } = await visit(`${organization}/incidents/${id}`);
        const [investigation] = props.investigations;
        return investigation.status === "completed" && investigation;
      },
    );
    assert.equal(result.summary, "Verified");
    const [event] = await processedEvents(application.location, 1);
    assert.equal(result.evidence[0].event_id, event.id);
    assert.deepEqual(available_events, [event.id]);
    assert.equal(requests.length, 1);
    assert.equal(requests[0].authorization, `Bearer ${key}`);
    assert(!requests[0].body.includes("not-a-real"), "The model saw a secret");
    const settings = JSON.stringify(await visit(`${organization}/ai`));
    assert(!settings.includes(key), "The settings page contains the key");
    await visit(`${organization}/ai`, {}, "DELETE");
  } finally {
    model.close();
  }
}

/** Checks email with a stand-in for the mail server. */
async function verifyNotifications(organization) {
  let mail = "";
  const server = createTcpServer((socket) => {
    let inData = false;
    let rest = "";
    socket.on("error", () => {});
    socket.write("220 verify\r\n");
    socket.on("data", (chunk) => {
      const lines = (rest + chunk).split("\r\n");
      rest = lines.pop();
      for (const line of lines) {
        mail += `${line}\n`;
        if (inData && line !== ".") continue;
        inData = line === "DATA";
        socket.write(inData ? "354 go on\r\n" : "250 ok\r\n");
      }
    });
  });
  // The worker runs in a container, so it can't reach 127.0.0.1.
  await new Promise((resolve) =>
    server.listen(Number(process.env.MAIL_PORT), "0.0.0.0", resolve),
  );
  try {
    const name = "Notified";
    const application = await createApplication(organization, name, "other");
    const settings = `${organization}/notifications`;
    const { location } = await visit(`${settings}/destinations`, {
      name: "Verify",
      channel: "email",
      email: "team@example.com",
      webhook: "",
      application_id: application.location.split("/").pop(),
      environment: null,
      min_severity: "high",
      on_opened: true,
      on_investigated: false,
    });
    assert.equal(location, settings);
    await send(application.apiKey, {
      severity: "error",
      message: "Broken, password=not-a-real-password",
    });
    const [{ id }] = await incidentsOf(organization, name, () => true);
    await waitFor("the notification", async () => {
      const { props } = await visit(settings);
      return props.latest[0].status === "sent";
    });
    // Long lines are split, with "=" at the end.
    mail = mail.replaceAll("=\n", "");
    assert(mail.includes("RCPT TO:<team@example.com>"));
    assert(mail.includes("Subject: New incident: Broken"));
    assert(mail.includes(`${organization}/incidents/${id}`));
    assert(!mail.includes("not-a-real"), "The email contains a secret");
  } finally {
    server.close();
  }
}

async function verifyExample(organization, name) {
  const { framework, port, command, paths, expected } = examples[name];
  const { location, apiKey } = await createApplication(
    organization,
    name,
    framework,
  );
  const child = spawn(...command, {
    cwd: fileURLToPath(new URL(name, import.meta.url)),
    stdio: ["ignore", "inherit", "inherit"],
    env: {
      ...process.env,
      PORT: String(port),
      APP_KEY: `base64:${randomBytes(32).toString("base64")}`,
      SESSION_DRIVER: "file",
      CACHE_STORE: "file",
      QUEUE_CONNECTION: "sync",
      SUZZAI_API_KEY: apiKey,
      SUZZAI_ENDPOINT: base,
    },
  });
  try {
    const site = `http://127.0.0.1:${port}`;
    await waitFor(name, async () => (await fetch(site)).ok);
    const fail = async () => {
      for (const path of paths) {
        assert.equal((await fetch(site + path)).status, 500);
      }
    };
    await fail();
    await fail();
    const events = await processedEvents(location, expected.length * 2);
    const titles = new Set(events.map((event) => event.title));
    assert.deepEqual([...titles].sort(), expected);
    for (const event of events) {
      const page = JSON.stringify(
        await visit(`${location}/events/${event.id}`),
      );
      assert(!page.includes("not-a-real"), "A secret reached the server");
      assert(page.includes("/{id}") || page.includes("/:id"));
    }

    const incidents = await incidentsOf(organization, name, (list) =>
      list.every((incident) => incident.occurrences === 2),
    );
    assert.equal(incidents.length, expected.length, "Repeats were not grouped");
    for (const { id } of incidents) {
      const { location } = await visit(
        `${organization}/incidents/${id}/status`,
        {
          status: "resolved",
          note: "Verified",
        },
      );
      assert.equal(location, `${organization}/incidents/${id}`);
    }
    await fail();
    const reopened = await incidentsOf(
      organization,
      name,
      (list) => list.length === expected.length,
    );
    assert.deepEqual(
      reopened.map(({ id }) => id).sort(),
      incidents.map(({ id }) => id).sort(),
    );
  } finally {
    child.kill();
  }
}

const html = await (await fetch(`${base}/status`)).text();
version = JSON.parse(/data-page="app">(.*?)<\/script>/.exec(html)[1]).version;
await visit("/register", {
  name: "Verify",
  email: "verify@example.com",
  password: randomBytes(16).toString("hex"),
});
const { location: organization } = await visit("/organizations/new", {
  name: "Verify",
});
await verifyIngestion(organization);
console.log("ingestion works");
await verifyInvestigation(organization);
console.log("AI investigation works");
if (process.env.MAIL_PORT) {
  await verifyNotifications(organization);
  console.log("notifications work");
}
for (const name of names) {
  await verifyExample(organization, name);
  console.log(`the ${name} example works`);
}
