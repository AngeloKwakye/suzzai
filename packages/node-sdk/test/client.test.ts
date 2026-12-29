import { readFileSync } from "node:fs";
import { Ajv2020 } from "ajv/dist/2020.js";
import formats from "ajv-formats";
import express from "express";
import { afterEach, expect, it, vi } from "vitest";
import {
  Suzzai,
  errorHandler,
  requestHandler,
  type SuzzaiOptions,
} from "../src/index.js";
import { startServer } from "./server.js";

const schema = JSON.parse(
  readFileSync(
    new URL("../../contracts/schemas/telemetry-event-v1.json", import.meta.url),
    "utf8",
  ),
);
const ajv = new Ajv2020({ strict: false });
formats.default(ajv);
const isValid = ajv.compile(schema);

const cleanups: (() => unknown)[] = [];
afterEach(async () => {
  for (const cleanup of cleanups.splice(0)) await cleanup();
  vi.restoreAllMocks();
});

async function setUp(
  options: Partial<SuzzaiOptions> = {},
  reply?: Parameters<typeof startServer>[0],
) {
  const server = await startServer(reply);
  const problems: string[] = [];
  const suzzai = new Suzzai({
    apiKey: "szi_test",
    endpoint: server.endpoint,
    onProblem: (problem) => problems.push(problem),
    ...options,
  });
  suzzai.initialize();
  cleanups.push(() => suzzai.close(0), server.stop);
  return { suzzai, server, problems };
}

it("sends a sanitized exception that matches the contract", async () => {
  const { suzzai, server } = await setUp({ service: "shop", release: "1.2" });
  suzzai.setTag("region", "eu");
  suzzai.captureException(
    new TypeError("no connection to postgres://app:hunter2@db/x", {
      cause: new Error("password=hunter2"),
    }),
    { tags: { db_password: "hunter2", attempt: 2 }, user: { id: 7 } },
  );
  expect(await suzzai.flush()).toBe(true);

  const [event] = server.events;
  expect(isValid(event), JSON.stringify(isValid.errors)).toBe(true);
  expect(JSON.stringify(event)).not.toContain("hunter2");
  expect(event).toMatchObject({
    type: "exception",
    service: { name: "shop", version: "1.2" },
    exception: {
      type: "TypeError",
      message: "no connection to postgres://app:[redacted]@db/x",
    },
    user: { id: "7" },
    tags: { region: "eu", db_password: "[redacted]", attempt: "2" },
  });
  expect(event?.exception?.stack_trace).toContain("Caused by: Error");
  expect(server.requests[0]?.headers.authorization).toBe("Bearer szi_test");
});

it("copes with anything that can be thrown", async () => {
  const { suzzai, server, problems } = await setUp();
  const circular: Record<string, unknown> = { token: "hunter2" };
  circular["self"] = circular;
  const unnamed = new Error("x");
  unnamed.name = "";
  const hostile = new Proxy(new Error("x"), {
    get() {
      throw new Error("hunter2");
    },
  });
  const thrown = [
    "text",
    null,
    undefined,
    42,
    circular,
    unnamed,
    new Error("\0 half an emoji \ud83d"),
    new Error("💥".repeat(20_000)),
    hostile,
  ];
  for (const value of thrown) suzzai.captureException(value);
  await suzzai.flush();
  expect(server.events).toHaveLength(thrown.length - 1);
  for (const event of server.events) {
    expect(isValid(event), JSON.stringify(isValid.errors)).toBe(true);
  }
  expect(JSON.stringify(server.events)).not.toContain("hunter2");
  expect(problems).toHaveLength(1);
  expect(problems[0]).not.toContain("hunter2");
});

it("captures messages, and each error once", async () => {
  const { suzzai, server } = await setUp({
    ignore: ["AbortError", /^Error: skip/],
  });
  const error = new Error("once");
  suzzai.captureException(error);
  suzzai.captureException(error);
  suzzai.captureException(new Error("skip this"));
  suzzai.captureMessage("Payment provider is slow", "warning");
  suzzai.captureMessage("");
  await suzzai.flush();
  expect(server.events.map((event) => event.type)).toEqual([
    "exception",
    "log",
  ]);
  expect(server.events.every((event) => isValid(event))).toBe(true);
});

it("applies custom redaction, beforeSend and sampling", async () => {
  const { suzzai, server } = await setUp({
    redact: [/customer-\d+/i],
    beforeSend: (event) => (event.message === "drop" ? null : event),
  });
  suzzai.captureMessage("Customer-1 and customer-22 failed");
  suzzai.captureMessage("drop");
  await suzzai.flush();
  expect(server.events.map((event) => event.message)).toEqual([
    "[redacted] and [redacted] failed",
  ]);

  const sampled = await setUp({ sampleRate: 0 });
  sampled.suzzai.captureMessage("x");
  await sampled.suzzai.flush();
  expect(sampled.server.requests).toHaveLength(0);
});

it("sends in batches", async () => {
  const { suzzai, server } = await setUp();
  for (let i = 0; i < 120; i++) suzzai.captureMessage(`n${i}`);
  await suzzai.flush();
  expect(server.events).toHaveLength(120);
  expect(server.requests).toHaveLength(3);
});

it("retries when the server is busy, and respects its wait time", async () => {
  vi.spyOn(Math, "random").mockReturnValue(0);
  const { suzzai, server } = await setUp({}, (attempt) => {
    if (attempt === 1) return { status: 503 };
    if (attempt === 2) return { status: 429, headers: { "retry-after": "1" } };
    return { status: 202 };
  });
  const start = Date.now();
  suzzai.captureMessage("x");
  expect(await suzzai.flush()).toBe(true);
  expect(server.events).toHaveLength(1);
  expect(Date.now() - start).toBeGreaterThanOrEqual(950);
});

it("gives up on refused events and after repeated failures", async () => {
  vi.spyOn(Math, "random").mockReturnValue(0);
  const refused = await setUp({}, () => ({ status: 401 }));
  refused.suzzai.captureMessage("x");
  expect(await refused.suzzai.flush()).toBe(true);
  expect(refused.server.requests).toHaveLength(1);
  expect(refused.problems[0]).toContain("401");

  const broken = await setUp({}, () => ({ status: 500 }));
  broken.suzzai.captureMessage("x");
  expect(await broken.suzzai.flush()).toBe(true);
  expect(broken.server.requests).toHaveLength(5);
});

it("never sends the key to another address", async () => {
  vi.spyOn(Math, "random").mockReturnValue(0);
  const other = await startServer();
  cleanups.push(other.stop);
  const { suzzai } = await setUp({}, () => ({
    status: 307,
    headers: { location: other.endpoint },
  }));
  suzzai.captureMessage("x");
  await suzzai.flush();
  expect(other.requests).toHaveLength(0);
});

it("limits memory and time when the server hangs", async () => {
  const { suzzai, server, problems } = await setUp(
    { maxQueueSize: 10, timeoutMs: 100 },
    () => "hang",
  );
  const start = performance.now();
  for (let i = 0; i < 5000; i++) suzzai.captureMessage("x");
  expect(performance.now() - start).toBeLessThan(500);
  expect(problems).toEqual([
    "[suzzai] The queue is full, so events are being dropped.",
  ]);
  expect(await suzzai.flush(150)).toBe(false);
  expect(server.requests.length).toBeGreaterThan(0);
});

it("does nothing when disabled, unconfigured or closed", async () => {
  const disabled = await setUp({ enabled: false });
  const unconfigured = await setUp({ apiKey: undefined });
  const closed = await setUp();
  await closed.suzzai.close();
  for (const { suzzai, server } of [disabled, unconfigured, closed]) {
    suzzai.captureException(new Error("x"));
    suzzai.setTag("a", "b");
    expect(await suzzai.flush()).toBe(true);
    expect(server.requests).toHaveLength(0);
  }
  expect(unconfigured.problems).toHaveLength(1);
  expect(disabled.problems).toHaveLength(0);
});

it("reports Express errors and keeps requests apart", async () => {
  const { suzzai, server } = await setUp();
  const app = express();
  app.use(requestHandler(suzzai));
  app.get("/users/:id", async (request) => {
    suzzai.setUserContext({ id: request.params.id });
    await new Promise((done) => setTimeout(done, 20));
    throw new Error(`failed ${request.params.id}`);
  });
  app.get("/missing", () => {
    throw Object.assign(new Error("nope"), { status: 404 });
  });
  app.use(errorHandler(suzzai));
  app.use(((_error, _request, response, _next) => {
    response.status(500).send("the application's own error page");
  }) as express.ErrorRequestHandler);
  const listener = app.listen(0);
  cleanups.push(() => listener.close());
  const { port } = listener.address() as { port: number };
  const get = (path: string) => fetch(`http://127.0.0.1:${port}${path}`);

  const [response] = await Promise.all([
    get("/users/1?token=hunter2"),
    get("/users/2"),
    get("/missing"),
  ]);
  expect(await response?.text()).toBe("the application's own error page");
  await suzzai.flush();
  expect(server.events).toHaveLength(2);
  for (const event of server.events) {
    expect(isValid(event)).toBe(true);
    expect(event.request).toEqual({ method: "GET", path: "/users/:id" });
    expect(event.exception?.message).toBe(`failed ${event.user?.id}`);
    expect(event.service.framework).toBe("express");
  }
  suzzai.captureMessage("outside a request");
  await suzzai.flush();
  expect(server.events[2]?.user).toBeUndefined();
});
