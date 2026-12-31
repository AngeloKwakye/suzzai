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
  ai_enabled: boolean;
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

export type IncidentStatus =
  "open" | "investigating" | "acknowledged" | "resolved" | "ignored";
export type IncidentSeverity =
  "critical" | "high" | "medium" | "low" | "informational";

export interface Issue {
  id: string;
  environment: string;
  title: string;
  occurrences: number;
  first_seen_at: string;
  last_seen_at: string;
  incident_id: string | null;
  incident_status: IncidentStatus | null;
}

export interface Incident {
  id: string;
  title: string;
  severity: IncidentSeverity;
  status: IncidentStatus;
  application_id: string;
  application: string;
  environment: string;
  assignee_id: string | null;
  assignee: string | null;
  occurrences: number;
  detected_at: string;
  opened_at: string;
  last_seen_at: string;
}

export interface Activity {
  id: string;
  /** Null when suzzai did it, or when the person's account is gone. */
  actor: string | null;
  created_at: string;
  kind: string;
  data: {
    from?: string;
    to?: string;
    note?: string;
    name?: string | null;
  };
}

export type AiProvider = "anthropic" | "openai" | "openai_compatible";

export interface AiSettings {
  provider: AiProvider;
  model: string;
  base_url: string | null;
  key_hint: string | null;
  automatic: boolean;
  daily_limit: number;
}

export interface AiUsage {
  today: number;
  input_tokens: number;
  output_tokens: number;
}

export type Risk = "low" | "medium" | "high";

export interface Investigation {
  id: string;
  trigger: "opened" | "reopened" | "critical" | "requested";
  requested_by: string | null;
  status: "queued" | "running" | "completed" | "failed";
  provider: AiProvider | null;
  model: string | null;
  result: {
    summary: string;
    severity: IncidentSeverity;
    probable_cause: { description: string; confidence: number };
    evidence: { event_id: string; explanation: string }[];
    affected_components: string[];
    recommended_actions: { description: string; risk: Risk }[];
    limitations: string[];
  } | null;
  error: string | null;
  created_at: string;
  completed_at: string | null;
  available_events: string[];
}

export type Channel = "slack" | "email";

export interface Destination {
  id: string;
  name: string;
  channel: Channel;
  email: string | null;
  /** Null for every application, and for every environment. */
  application_id: string | null;
  application: string | null;
  environment: string | null;
  min_severity: IncidentSeverity;
  on_opened: boolean;
  on_investigated: boolean;
}

export interface Notification {
  id: string;
  destination: string;
  kind: "test" | "opened" | "reopened" | "investigated";
  incident_id: string | null;
  title: string | null;
  status: "queued" | "sent" | "failed";
  attempts: number;
  error: string | null;
  created_at: string;
}
