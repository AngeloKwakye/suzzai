import type {
  AiProvider,
  Framework,
  IncidentSeverity,
  IncidentStatus,
  Notification,
  Risk,
  Role,
  Severity,
} from "./types";

const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });

const timeFormat = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "medium",
});

export const formatDate = (iso: string) => dateFormat.format(new Date(iso));
export const formatTime = (iso: string) => timeFormat.format(new Date(iso));

export const severityVariant = {
  debug: "muted",
  info: "info",
  warning: "warning",
  error: "danger",
  critical: "danger",
} as const satisfies Record<Severity, string>;

export const roleItems: { value: Role; label: string }[] = [
  { value: "member", label: "Member" },
  { value: "admin", label: "Admin" },
  { value: "owner", label: "Owner" },
];

export const frameworkItems: { value: Framework; label: string }[] = [
  { value: "node", label: "Node.js" },
  { value: "laravel", label: "Laravel" },
  { value: "other", label: "Other" },
];

export const roleLabel = (role: Role) =>
  roleItems.find((item) => item.value === role)?.label;

export const frameworkLabel = (framework: Framework) =>
  frameworkItems.find((item) => item.value === framework)?.label;

export const canManage = (role: Role | undefined) =>
  role === "owner" || role === "admin";

export const incidentSeverityItems: {
  value: IncidentSeverity;
  label: string;
}[] = [
  { value: "critical", label: "Critical" },
  { value: "high", label: "High" },
  { value: "medium", label: "Medium" },
  { value: "low", label: "Low" },
  { value: "informational", label: "Informational" },
];

export const incidentSeverityVariant = {
  critical: "danger",
  high: "danger",
  medium: "warning",
  low: "info",
  informational: "muted",
} as const satisfies Record<IncidentSeverity, string>;

export const incidentStatus = {
  open: { label: "Open", variant: "danger" },
  acknowledged: { label: "Acknowledged", variant: "info" },
  investigating: { label: "Investigating", variant: "info" },
  resolved: { label: "Resolved", variant: "success" },
  ignored: { label: "Ignored", variant: "muted" },
} as const satisfies Record<IncidentStatus, { label: string; variant: string }>;

const numberFormat = new Intl.NumberFormat();

export const formatNumber = (count: number) => numberFormat.format(count);

/** The names to show, and the models to suggest. */
export const aiProviders: Record<AiProvider, { label: string; model: string }> =
  {
    anthropic: { label: "Anthropic", model: "claude-opus-5-6" },
    openai: { label: "OpenAI", model: "" },
    openai_compatible: {
      label: "OpenAI-compatible, such as Ollama",
      model: "",
    },
  };

export const riskVariant = {
  low: "success",
  medium: "warning",
  high: "danger",
} as const satisfies Record<Risk, string>;

export const formatTimes = (count: number) =>
  count === 1 ? "once" : `${numberFormat.format(count)} times`;

export const notificationStatus = {
  queued: { label: "Waiting", variant: "info" },
  sent: { label: "Sent", variant: "success" },
  failed: { label: "Failed", variant: "danger" },
} as const satisfies Record<
  Notification["status"],
  { label: string; variant: string }
>;
