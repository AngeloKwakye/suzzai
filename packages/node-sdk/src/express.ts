import type { IncomingMessage, ServerResponse } from "node:http";
import type { Suzzai } from "./client.js";

type Next = (error?: unknown) => void;

interface ExpressRequest extends IncomingMessage {
  originalUrl?: string;
  baseUrl?: string;
  route?: { path?: unknown };
}

/** Add this before your routes, so that each request has its own context. */
export function requestHandler(suzzai: Suzzai) {
  return (request: ExpressRequest, _response: ServerResponse, next: Next) => {
    suzzai.withRequest("express", () => describeRequest(request), next);
  };
}

/** Add this after your routes, and before your own error handler. */
export function errorHandler(suzzai: Suzzai) {
  return (
    error: unknown,
    _request: ExpressRequest,
    _response: ServerResponse,
    next: Next,
  ) => {
    if (statusOf(error) >= 500) suzzai.captureException(error);
    next(error);
  };
}

function describeRequest(request: ExpressRequest) {
  // The pattern, such as /users/:id, groups better and holds no personal data.
  const route = request.route?.path;
  const path =
    typeof route === "string"
      ? `${request.baseUrl ?? ""}${route}`
      : (request.originalUrl ?? request.url ?? "/");
  const id = request.headers["x-request-id"];
  return {
    method: request.method ?? "GET",
    path,
    ...(typeof id === "string" && id ? { request_id: id } : {}),
  };
}

/** Errors with a 4xx status, such as "not found", aren't faults. */
function statusOf(error: unknown): number {
  if (typeof error !== "object" || error === null) return 500;
  const { status, statusCode } = error as Record<string, unknown>;
  const value = Number(status ?? statusCode ?? 500);
  return Number.isNaN(value) ? 500 : value;
}
