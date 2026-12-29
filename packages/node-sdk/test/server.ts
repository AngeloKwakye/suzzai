import { createServer, type IncomingHttpHeaders } from "node:http";
import type { AddressInfo } from "node:net";
import type { TelemetryEvent } from "../src/index.js";

type Reply = { status: number; headers?: Record<string, string> } | "hang";

/** A stand-in for the suzzai server. */
export async function startServer(reply: (attempt: number) => Reply = ok) {
  const events: TelemetryEvent[] = [];
  const requests: { url: string; headers: IncomingHttpHeaders }[] = [];
  const server = createServer(async (request, response) => {
    let body = "";
    for await (const chunk of request) body += chunk;
    requests.push({ url: request.url ?? "", headers: request.headers });
    const result = reply(requests.length);
    if (result === "hang") return;
    if (result.status < 300) events.push(...JSON.parse(body).events);
    response.writeHead(result.status, result.headers).end("{}");
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  return {
    endpoint: `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
    events,
    requests,
    stop: () => {
      server.closeAllConnections();
      server.close();
    },
  };
}

function ok(): Reply {
  return { status: 202 };
}
