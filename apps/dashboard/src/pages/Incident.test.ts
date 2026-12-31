import { router } from "@inertiajs/vue3";
import { mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import type { Activity, Incident as IncidentData } from "../types";
import Incident from "./Incident.vue";
import Incidents from "./Incidents.vue";

vi.mock("@inertiajs/vue3", () => ({
  Link: { props: ["href"], template: "<a :href='href'><slot /></a>" },
  router: { post: vi.fn(), get: vi.fn() },
  usePoll: () => ({ start: vi.fn(), stop: vi.fn() }),
}));

afterEach(() => vi.clearAllMocks());

const organization = { name: "Acme", slug: "acme", role: "member" as const };
const incident: IncidentData = {
  id: "i1",
  title: "Timeout: no answer",
  severity: "high",
  status: "open",
  application_id: "a1",
  application: "Shop",
  environment: "production",
  assignee_id: null,
  assignee: null,
  occurrences: 1200,
  detected_at: "2026-01-01T00:00:00Z",
  opened_at: "2026-01-01T00:00:00Z",
  last_seen_at: "2026-01-01T00:00:00Z",
};
const global = {
  stubs: {
    AppShell: { template: "<div><slot name='actions' /><slot /></div>" },
  },
};
const at = { created_at: "2026-01-01T00:00:00Z" };
const activity: Activity[] = [
  {
    ...at,
    id: "3",
    actor: "Ada",
    kind: "status_changed",
    data: { from: "open", to: "resolved", note: "Rolled back" },
  },
  { ...at, id: "2", actor: "Ada", kind: "assigned", data: { name: "Bob" } },
  { ...at, id: "1", actor: null, kind: "opened", data: {} },
];

it("offers the allowed changes and tells what happened", async () => {
  const wrapper = mount(Incident, {
    props: {
      organization,
      incident,
      issueId: "s1",
      nextStatuses: ["acknowledged", "resolved"],
      latestEvent: null,
      investigations: [],
      hasAi: false,
      activity,
      members: [],
      errors: {},
    },
    global,
  });
  const buttons = wrapper.findAll("button").map((button) => button.text());
  expect(buttons).toContain("Acknowledge");
  expect(buttons).toContain("Resolve");
  expect(buttons).not.toContain("Reopen");
  for (const text of [
    "Ada marked it as resolved",
    "Rolled back",
    "Ada assigned it to Bob",
    "suzzai opened this incident",
    "deleted because of their age",
  ]) {
    expect(wrapper.text()).toContain(text);
  }

  const acknowledge = wrapper
    .findAll("button")
    .find((button) => button.text() === "Acknowledge");
  await acknowledge?.trigger("click");
  expect(router.post).toHaveBeenCalledWith(
    "/orgs/acme/incidents/i1/status",
    { status: "acknowledged" },
    expect.anything(),
  );
});

it("keeps the filters when searching and paging", async () => {
  const wrapper = mount(Incidents, {
    props: {
      organization,
      incidents: [incident],
      more: true,
      isFirstPage: true,
      search: { status: "all", severity: "high", q: "a&b", mine: true },
    },
    global,
  });
  const filters = "status=all&severity=high&q=a%26b&mine=true";
  const links = wrapper.findAll("a").map((link) => link.attributes("href"));
  expect(links).toEqual([
    "/orgs/acme/incidents/i1",
    `/orgs/acme/incidents?${filters}&before=i1`,
  ]);
  await wrapper.get("form").trigger("submit");
  expect(router.get).toHaveBeenCalledWith(
    `/orgs/acme/incidents?${filters}`,
    {},
    expect.anything(),
  );
});
