import { setTimeout as sleep } from "node:timers/promises";
import type { TelemetryEvent } from "./event.js";

export interface TransportOptions {
  apiKey: string;
  endpoint: string;
  maxQueueSize: number;
  flushIntervalMs: number;
  timeoutMs: number;
  /** Receives problems with sending. Must not throw. */
  report: (problem: string) => void;
}

const BATCH_EVENTS = 50;
const BATCH_BYTES = 900_000;
const MAX_ATTEMPTS = 5;
const MAX_WAIT_MS = 60_000;

/**
 * Sends events in the background. Memory use is bounded: when the queue is
 * full, new events are dropped.
 */
export class Transport {
  #queue: string[] = [];
  #timer: NodeJS.Timeout | undefined;
  #sending: Promise<void> | undefined;
  #dropped = 0;
  readonly #options: TransportOptions;
  readonly #url: string;

  constructor(options: TransportOptions) {
    this.#options = options;
    this.#url = `${options.endpoint.replace(/\/+$/, "")}/api/v1/ingest/batch`;
  }

  add(event: TelemetryEvent): void {
    if (this.#queue.length >= this.#options.maxQueueSize) {
      if (this.#dropped++ === 0) {
        this.#options.report("The queue is full, so events are being dropped.");
      }
      return;
    }
    this.#queue.push(JSON.stringify(event));
    if (this.#queue.length >= BATCH_EVENTS) {
      this.#start();
    } else {
      this.#timer ??= setTimeout(
        () => this.#start(),
        this.#options.flushIntervalMs,
      ).unref();
    }
  }

  /** Resolves to whether everything was sent within the time given. */
  async flush(timeoutMs: number): Promise<boolean> {
    const deadline = new AbortController();
    const expired = sleep(timeoutMs, false, { signal: deadline.signal }).catch(
      () => false,
    );
    const finished = (async () => {
      while (this.#queue.length > 0 || this.#sending) {
        this.#start();
        await this.#sending;
      }
      return true;
    })();
    const result = await Promise.race([finished, expired]);
    deadline.abort();
    return result;
  }

  #start(): void {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    this.#sending ??= this.#drain().finally(() => {
      this.#sending = undefined;
    });
  }

  async #drain(): Promise<void> {
    while (this.#queue.length > 0) {
      await this.#send(this.#takeBatch());
      this.#dropped = 0;
    }
  }

  #takeBatch(): string[] {
    let bytes = 0;
    let count = 0;
    for (const event of this.#queue.slice(0, BATCH_EVENTS)) {
      bytes += Buffer.byteLength(event);
      if (count > 0 && bytes > BATCH_BYTES) break;
      count++;
    }
    return this.#queue.splice(0, count);
  }

  async #send(batch: string[]): Promise<void> {
    const body = `{"events":[${batch.join(",")}]}`;
    for (let attempt = 1; ; attempt++) {
      const outcome = await this.#attempt(body);
      if (outcome === "done") return;
      if (outcome.final || attempt === MAX_ATTEMPTS) {
        this.#options.report(
          `Could not send ${batch.length} event(s): ${outcome.problem}`,
        );
        return;
      }
      // Random waits keep many processes from retrying at the same moment.
      const backoff = Math.random() * 1000 * 2 ** attempt;
      const wait = Math.min(outcome.retryAfterMs ?? backoff, MAX_WAIT_MS);
      await sleep(wait, undefined, { ref: false });
    }
  }

  async #attempt(
    body: string,
  ): Promise<
    "done" | { problem: string; final: boolean; retryAfterMs?: number }
  > {
    try {
      const response = await fetch(this.#url, {
        method: "POST",
        headers: {
          authorization: `Bearer ${this.#options.apiKey}`,
          "content-type": "application/json",
        },
        body,
        // Following a redirect could hand the key to another server.
        redirect: "error",
        signal: AbortSignal.timeout(this.#options.timeoutMs),
      });
      if (response.ok) {
        const { rejected = [] } = (await response.json()) as {
          rejected?: { message: string }[];
        };
        if (rejected[0]) {
          this.#options.report(
            `suzzai rejected ${rejected.length} event(s): ${rejected[0].message}`,
          );
        }
        return "done";
      }
      await response.body?.cancel();
      const seconds = Number(response.headers.get("retry-after") ?? NaN);
      return {
        problem: `the server responded with status ${response.status}`,
        final: response.status < 500 && response.status !== 429,
        ...(seconds >= 0 ? { retryAfterMs: seconds * 1000 } : {}),
      };
    } catch (error) {
      const name = error instanceof Error ? error.name : "unknown error";
      return {
        problem: name === "TimeoutError" ? "timed out" : "no connection",
        final: false,
      };
    }
  }
}
