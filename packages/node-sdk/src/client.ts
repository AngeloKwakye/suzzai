import { AsyncLocalStorage } from "node:async_hooks";
import {
  cleanMessage,
  cleanPath,
  cleanTags,
  describeError,
  label,
  newEvent,
  type EventContext,
  type RequestInfo,
  type Severity,
  type TelemetryEvent,
} from "./event.js";
import { redactText } from "./redact.js";
import { Transport } from "./transport.js";

export interface SuzzaiOptions {
  /** The SDK key of one environment. Without it, the SDK does nothing. */
  apiKey: string | undefined;
  /** The address of your suzzai server. */
  endpoint: string | undefined;
  /** What to call this application in events. */
  service?: string;
  /** The version of your application. */
  release?: string | undefined;
  enabled?: boolean;
  capture?: {
    /** Report errors that nothing catches, just before the process exits. */
    uncaught?: boolean;
    /** Add the method and path to errors in requests. */
    requests?: boolean;
  };
  /** The share of events to send, from 0 to 1. */
  sampleRate?: number;
  /** Skip errors whose "Type: message" contains or matches one of these. */
  ignore?: (string | RegExp)[];
  /** Also remove text that matches these. */
  redact?: RegExp[];
  /** Change an event, or return null to drop it. */
  beforeSend?: (event: TelemetryEvent) => TelemetryEvent | null;
  /** How many events to hold in memory while waiting to send. */
  maxQueueSize?: number;
  flushIntervalMs?: number;
  timeoutMs?: number;
  /** Receives problems with the SDK itself. Defaults to `console.warn`. */
  onProblem?: (problem: string) => void;
}

interface Scope {
  tags: Record<string, unknown>;
  user?: { id: string };
  request?: () => RequestInfo;
}

const EXIT_FLUSH_MS = 2000;

export class Suzzai {
  readonly #options: SuzzaiOptions;
  readonly #globalScope: Scope = { tags: {} };
  readonly #requestScope = new AsyncLocalStorage<Scope>();
  /** Errors already captured, so that rethrowing doesn't report them twice. */
  readonly #seen = new WeakSet<object>();
  readonly #reported = new Set<string>();
  #transport: Transport | undefined;
  #framework: string | undefined;

  constructor(options: SuzzaiOptions) {
    this.#options = options;
  }

  /** Starts capturing. Calling it again has no effect. */
  initialize(): void {
    if (this.#transport || this.#options.enabled === false) return;
    const { apiKey, endpoint } = this.#options;
    if (!apiKey || !endpoint || !URL.canParse(endpoint)) {
      this.#report("Not started: apiKey and endpoint are required.");
      return;
    }
    this.#transport = new Transport({
      apiKey,
      endpoint,
      maxQueueSize: this.#options.maxQueueSize ?? 250,
      flushIntervalMs: this.#options.flushIntervalMs ?? 1000,
      timeoutMs: this.#options.timeoutMs ?? 5000,
      report: (problem) => this.#report(problem),
    });
    if (this.#options.capture?.uncaught !== false) {
      process.on("uncaughtException", this.#onUncaught);
    }
    // Only once, because sending makes Node.js emit this event again.
    process.once("beforeExit", this.#onBeforeExit);
  }

  captureException(error: unknown, context: EventContext = {}): void {
    this.#capture(context, () => {
      if (typeof error === "object" && error !== null) {
        if (this.#seen.has(error)) return null;
        this.#seen.add(error);
      }
      const event = this.#newEvent("exception", context.severity ?? "error");
      event.exception = describeError(error);
      const { type, message } = event.exception;
      return this.#isIgnored(`${type}: ${message}`) ? null : event;
    });
  }

  captureMessage(
    message: string,
    severity: Severity = "info",
    context: EventContext = {},
  ): void {
    this.#capture(context, () => {
      const event = this.#newEvent("log", severity);
      event.message = cleanMessage(String(message));
      return event.message && !this.#isIgnored(event.message) ? event : null;
    });
  }

  /** Applies to the current request, or to everything outside of one. */
  setTag(name: string, value: string | number | boolean): void {
    this.#scope().tags[name] = value;
  }

  /** Applies to the current request, or to everything outside of one. */
  setUserContext(user: { id: string | number } | null): void {
    const scope = this.#scope();
    if (user) scope.user = { id: String(user.id) };
    else delete scope.user;
  }

  /** Sends waiting events. Resolves to whether all of them were handled. */
  async flush(timeoutMs = 5000): Promise<boolean> {
    return (await this.#transport?.flush(timeoutMs)) ?? true;
  }

  /** Sends waiting events and stops. Call this when shutting down. */
  async close(timeoutMs = 5000): Promise<boolean> {
    process.off("uncaughtException", this.#onUncaught);
    process.off("beforeExit", this.#onBeforeExit);
    const transport = this.#transport;
    this.#transport = undefined;
    return (await transport?.flush(timeoutMs)) ?? true;
  }

  /**
   * Runs `work` with its own tags and user. Framework integrations use this to
   * keep requests apart.
   */
  withRequest<T>(
    framework: string,
    request: () => RequestInfo,
    work: () => T,
  ): T {
    this.#framework = framework;
    const scope: Scope = { tags: {} };
    if (this.#options.capture?.requests !== false) scope.request = request;
    return this.#requestScope.run(scope, work);
  }

  #scope(): Scope {
    return this.#requestScope.getStore() ?? this.#globalScope;
  }

  #newEvent(type: TelemetryEvent["type"], severity: Severity) {
    const { service, release } = this.#options;
    return newEvent(type, severity, {
      name: label(service ?? "") || "node",
      ...(release ? { version: label(release) } : {}),
      runtime: `node-${process.versions.node}`,
      ...(this.#framework ? { framework: this.#framework } : {}),
    });
  }

  /** Nothing in here may throw, because it runs inside someone's error path. */
  #capture(context: EventContext, create: () => TelemetryEvent | null): void {
    if (!this.#transport) return;
    try {
      if (Math.random() >= (this.#options.sampleRate ?? 1)) return;
      let event = create();
      if (!event) return;

      const scope = this.#scope();
      const tags = cleanTags({
        ...this.#globalScope.tags,
        ...scope.tags,
        ...context.tags,
      });
      if (Object.keys(tags).length > 0) event.tags = tags;
      const user = context.user ?? scope.user ?? this.#globalScope.user;
      const userId = user && label(String(user.id));
      if (userId) event.user = { id: userId };
      const request = scope.request?.();
      if (request) {
        const id = request.request_id && label(request.request_id);
        event.request = {
          method: label(request.method).slice(0, 20) || "GET",
          path: cleanPath(request.path),
          ...(id ? { request_id: id } : {}),
        };
      }

      if (this.#options.redact?.length) event = this.#redactCustom(event);
      if (this.#options.beforeSend) event = this.#options.beforeSend(event);
      if (event) this.#transport.add(event);
    } catch (error) {
      const name = error instanceof Error ? error.name : "unknown error";
      this.#report(`Could not capture an event: ${name}`);
    }
  }

  #redactCustom(event: TelemetryEvent): TelemetryEvent {
    const redact = (text: string) =>
      (this.#options.redact ?? []).reduce(
        (result, pattern) =>
          result.replace(
            new RegExp(pattern, [...new Set(`${pattern.flags}g`)].join("")),
            "[redacted]",
          ),
        text,
      );
    if (event.message) event.message = redact(event.message);
    if (event.exception) {
      event.exception.message = redact(event.exception.message);
      const trace = event.exception.stack_trace;
      if (trace) event.exception.stack_trace = redact(trace);
    }
    if (event.request) event.request.path = redact(event.request.path) || "/";
    for (const [name, value] of Object.entries(event.tags ?? {})) {
      if (event.tags) event.tags[name] = redact(value);
    }
    return event;
  }

  #isIgnored(text: string): boolean {
    return (this.#options.ignore ?? []).some((rule) =>
      typeof rule === "string" ? text.includes(rule) : text.search(rule) >= 0,
    );
  }

  /** Says each kind of problem once, so that an outage doesn't flood logs. */
  #report(problem: string): void {
    const kind = problem.replace(/\d+/g, "#");
    if (this.#reported.has(kind) || this.#reported.size > 50) return;
    this.#reported.add(kind);
    try {
      const text = `[suzzai] ${redactText(problem)}`;
      (this.#options.onProblem ?? console.warn)(text);
    } catch {
      // The application's own handler failed, which is not ours to report.
    }
  }

  readonly #onUncaught = async (error: unknown) => {
    this.captureException(error, { severity: "critical" });
    // An application with its own handler decides what happens next.
    if (process.listenerCount("uncaughtException") > 1) return;
    // Adding a listener stops Node.js from exiting, so do what it would do.
    console.error(error);
    await this.flush(EXIT_FLUSH_MS);
    process.exit(1);
  };

  readonly #onBeforeExit = () => {
    // Sending keeps the process alive until it is done.
    void this.flush(EXIT_FLUSH_MS);
  };
}
