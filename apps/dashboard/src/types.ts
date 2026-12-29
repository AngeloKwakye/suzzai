export type Role = "owner" | "admin" | "member";
export type Framework = "node" | "laravel" | "other";

export interface User {
  id: string;
  name: string;
  email: string;
}

export interface Organization {
  name: string;
  slug: string;
  role: Role;
}

/** Props the server adds to every page for signed-in people. */
export type SignedInProps = {
  user: User;
  organizations: Organization[];
  organization: Organization | null;
};

export interface Offer {
  organization: string;
  slug: string;
  email: string;
  role: Role;
}

export interface Application {
  id: string;
  name: string;
  framework: Framework;
}

export interface ApiKey {
  id: string;
  name: string;
  hint: string;
  created_at: string;
  last_used_at: string | null;
  revoked_at: string | null;
}

export interface Environment {
  id: string;
  name: string;
  last_event_at: string | null;
  keys: ApiKey[];
}

export interface Member extends User {
  role: Role;
  joined_at: string;
}

export interface Invitation {
  id: string;
  email: string;
  role: Role;
  expires_at: string;
}

export type Severity = "debug" | "info" | "warning" | "error" | "critical";

export interface EventSummary {
  id: string;
  environment: string;
  type: "exception" | "log" | "job_failure";
  severity: Severity;
  title: string;
  received_at: string;
}

export interface EventDetail extends EventSummary {
  occurred_at: string;
  /** See packages/contracts. */
  payload: {
    sdk: { name: string; version: string };
    service: {
      name: string;
      version?: string;
      runtime?: string;
      framework?: string;
    };
    message?: string;
    exception?: { type: string; message: string; stack_trace?: string };
    request?: { method: string; path: string; request_id?: string };
    job?: { name: string; queue?: string; attempts?: number };
    user?: { id: string };
    tags?: Record<string, string>;
  };
}
