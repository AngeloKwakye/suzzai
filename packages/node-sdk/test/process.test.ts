import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { afterAll, beforeAll, expect, it } from "vitest";
import { startServer } from "./server.js";

/** These need a real process, because they are about how one ends. */

let server: Awaited<ReturnType<typeof startServer>>;
beforeAll(async () => {
  server = await startServer();
});
afterAll(() => server.stop());

function run(code: string, endpoint = server.endpoint) {
  const sdk = fileURLToPath(new URL("../dist/index.js", import.meta.url));
  const script = `
    import { Suzzai } from ${JSON.stringify(sdk)};
    const suzzai = new Suzzai({ apiKey: "k", endpoint: ${JSON.stringify(endpoint)} });
    suzzai.initialize();
    suzzai.initialize();
    ${code}`;
  return new Promise<{ code: unknown; stderr: string; ms: number }>((done) => {
    const start = Date.now();
    execFile(
      process.execPath,
      ["--input-type=module", "-e", script],
      (error, _stdout, stderr) =>
        done({ code: error?.code ?? 0, stderr, ms: Date.now() - start }),
    );
  });
}

it.each([
  ["an uncaught exception", `setTimeout(() => { throw new Error("boom") })`],
  ["an unhandled rejection", `Promise.reject(new Error("boom"))`],
])("reports %s, and still crashes", async (_name, code) => {
  server.events.length = 0;
  const result = await run(code);
  expect(result.code).toBe(1);
  expect(result.stderr).toContain("Error: boom");
  expect(server.events).toHaveLength(1);
  expect(server.events[0]?.severity).toBe("critical");
});

it("sends waiting events before a normal exit", async () => {
  server.events.length = 0;
  const result = await run(`suzzai.captureMessage("bye")`);
  expect(result.code).toBe(0);
  expect(server.events[0]?.message).toBe("bye");
});

it("lets the process exit when suzzai is down", async () => {
  const result = await run(`suzzai.captureMessage("x")`, "http://127.0.0.1:1");
  expect(result.code).toBe(0);
  expect(result.ms).toBeLessThan(4000);
});
