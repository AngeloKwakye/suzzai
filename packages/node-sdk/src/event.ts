import { randomUUID } from "node:crypto";
import { inspect } from "node:util";
import { redactNamed, redactText } from "./redact.js";

export type Severity = "debug" | "info" | "warning" | "error" | "critical";

/** An event as sent to suzzai. See `packages/contracts` for its schema. */
export interface TelemetryEvent {
  schema_version: "1.0";
  event_id: string;
  type: "exception" | "log";
  severity: Severity;
  occurred_at: string;
  sdk: { name: string; version: string };
  service: {
    name: string;
    version?: string;
    runtime?: string;
    framework?: string;
  };
  message?: string;
  exception?: { type: string; message: string; stack_trace?: string };
  request?: RequestInfo;
  user?: { id: string };
  tags?: Record<string, string>;
}

export interface RequestInfo {
  method: string;
  path: string;
  request_id?: string;
}

/** Details to add to one event. */
export interface EventContext {
  severity?: Severity;
  tags?: Record<string, string | number | boolean>;
  user?: { id: string | number };
}

export const SDK = { name: "@suzzai/node", version: "0.1.0" };

const LABEL_MAX = 200;
const MESSAGE_MAX = 8192;
const STACK_TRACE_MAX = 32768;
const PATH_MAX = 2048;
const TAGS_MAX = 32;
const TAG_NAME_MAX = 64;
const TAG_VALUE_MAX = 256;
const CAUSES_MAX = 5;

export function newEvent(
  type: TelemetryEvent["type"],
  severity: Severity,
  service: TelemetryEvent["service"],
): TelemetryEvent {
  return {
    schema_version: "1.0",
    event_id: randomUUID(),
    type,
    severity,
    occurred_at: new Date().toISOString(),
    sdk: SDK,
    service,
  };
}

export function describeError(
  error: unknown,
): NonNullable<TelemetryEvent["exception"]> {
  if (!(error instanceof Error)) {
    // Anything can be thrown, such as a string or a plain object.
    const text =
      typeof error === "string" ? error : inspect(error, { depth: 1 });
    return { type: "NonError", message: clean(text, MESSAGE_MAX) };
  }
  const stacks: string[] = [];
  let current: unknown = error;
  while (current instanceof Error && stacks.length < CAUSES_MAX) {
    stacks.push(String(current.stack ?? current));
    current = current.cause;
  }
  return {
    type: label(error.name) || "Error",
    message: clean(String(error.message), MESSAGE_MAX),
    stack_trace: clean(stacks.join("\nCaused by: "), STACK_TRACE_MAX),
  };
}

/** Redacts, removes characters that can't be stored, and limits the length. */
export function clean(text: string, max: number): string {
  // Cut long text first so that redaction stays fast, leaving enough that a
  // secret at the end is still recognizable.
  const redacted = redactText(text.slice(0, max * 2)).replaceAll("\0", "");
  // Cutting can split an emoji in half, which isn't valid JSON text.
  return redacted.slice(0, max).toWellFormed();
}

export const label = (text: string) => clean(String(text), LABEL_MAX);
export const cleanMessage = (text: string) => clean(text, MESSAGE_MAX);

export function cleanPath(path: string): string {
  return clean(path.split(/[?#]/, 1)[0] ?? "", PATH_MAX) || "/";
}

export function cleanTags(
  tags: Record<string, unknown>,
): Record<string, string> {
  return Object.fromEntries(
    Object.entries(tags)
      .filter(([name, value]) => name && value !== undefined && value !== null)
      .slice(0, TAGS_MAX)
      .map(([name, value]) => [
        clean(name, TAG_NAME_MAX),
        clean(
          redactNamed(name, String(value).slice(0, TAG_VALUE_MAX * 2)),
          TAG_VALUE_MAX,
        ),
      ]),
  );
}
