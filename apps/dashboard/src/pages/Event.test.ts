import { mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import type { EventDetail } from "../types";
import Event from "./Event.vue";
import Events from "./Events.vue";

vi.mock("@inertiajs/vue3", () => ({
  Link: { props: ["href"], template: "<a :href='href'><slot /></a>" },
}));

const event: EventDetail = {
  id: "e1",
  environment: "production",
  type: "job_failure",
  severity: "critical",
  title: "Timeout: <b>no answer</b>",
  received_at: "2026-01-01T00:00:00Z",
  occurred_at: "2026-01-01T00:00:00Z",
  payload: {
    sdk: { name: "suzzai/laravel", version: "0.1.0" },
    service: { name: "shop" },
    exception: { type: "Timeout", message: "<b>no answer</b>" },
    job: { name: "SendInvoice", attempts: 3 },
    tags: { region: "eu" },
  },
};
const context = {
  organization: { name: "Acme", slug: "acme", role: "member" as const },
  application: { id: "a1", name: "Shop", framework: "laravel" as const },
};
const global = {
  stubs: {
    AppShell: {
      props: ["title"],
      template: "<div>{{ title }}<slot name='actions' /><slot /></div>",
    },
  },
};

it("shows what an event contains, as plain text", () => {
  const wrapper = mount(Event, { props: { ...context, event }, global });
  for (const text of ["SendInvoice", "3", "shop", "region", "critical"]) {
    expect(wrapper.text()).toContain(text);
  }
  expect(wrapper.get("pre").text()).toBe("<b>no answer</b>");
  expect(wrapper.find("b").exists()).toBe(false);
  expect(wrapper.text()).not.toContain("Request");
});

it("links to each event and to older ones", () => {
  const props = {
    ...context,
    events: [event],
    issueId: null,
    more: true,
    isFirstPage: true,
  };
  const wrapper = mount(Events, { props, global });
  const base = "/orgs/acme/applications/a1/events";
  const links = wrapper.findAll("a").map((link) => link.attributes("href"));
  expect(links).toContain(`${base}/e1`);
  expect(links).toContain(`${base}?before=e1`);
  expect(links).not.toContain(base);

  const ofIssue = mount(Events, { props: { ...props, issueId: "s1" }, global });
  expect(ofIssue.findAll("a").map((link) => link.attributes("href"))).toContain(
    `${base}?before=e1&issue=s1`,
  );
});
