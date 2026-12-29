/**
 * Checks a new suzzai installation from start to finish: creates an account
 * and SDK keys, makes the example applications fail, and checks the events and incidents that result.
 *
 *   node examples/verify.mjs http://localhost:18080 express laravel
 *
 * It creates the first account, so never point it at an installation in use.
 */
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomBytes, randomUUID } from "node:crypto";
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
async function visit(path, body) {
  const response = await fetch(base + path, {
    method: body ? "POST" : "GET",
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

async function verifyIngestion(organization) {
  const { location, apiKey } = await createApplication(
    organization,
    "Plain HTTP",
    "other",
  );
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
      severity: "info",
      occurred_at: new Date().toISOString(),
      service: { name: "verify" },
      sdk: { name: "verify", version: "1" },
      message: "password=not-a-real-password",
    }),
  });
  assert.equal(response.status, 202);
  const [event] = await processedEvents(location, 1);
  assert.equal(event.title, "password=[redacted]");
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
for (const name of names) {
  await verifyExample(organization, name);
  console.log(`the ${name} example works`);
}
