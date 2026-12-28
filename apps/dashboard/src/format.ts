import type { Framework, Role } from "./types";

const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });

export const formatDate = (iso: string) => dateFormat.format(new Date(iso));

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
