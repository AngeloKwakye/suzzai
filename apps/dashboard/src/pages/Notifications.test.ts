import { router } from "@inertiajs/vue3";
import { mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import type { Destination, Notification } from "../types";
import Notifications from "./Notifications.vue";

vi.mock("@inertiajs/vue3", () => ({
  Link: { props: ["href"], template: "<a :href='href'><slot /></a>" },
  router: { post: vi.fn(), delete: vi.fn() },
  usePoll: () => ({ start: vi.fn(), stop: vi.fn() }),
}));

// The test environment has no layout.
vi.stubGlobal(
  "ResizeObserver",
  class {
    observe() {}
    unobserve() {}
    disconnect() {}
  },
);

afterEach(() => {
  vi.clearAllMocks();
  document.body.innerHTML = "";
});

const slack: Destination = {
  id: "d1",
  name: "On call",
  channel: "slack",
  email: null,
  application_id: null,
  application: null,
  environment: "production",
  min_severity: "high",
  on_opened: true,
  on_investigated: false,
};
const waiting: Notification = {
  id: "n1",
  destination: "On call",
  kind: "opened",
  incident_id: "i1",
  title: "Timeout <b>",
  status: "queued",
  attempts: 2,
  error: "Slack could not be reached.",
  created_at: "2026-01-01T00:00:00Z",
};

function page(props = {}) {
  return mount(Notifications, {
    attachTo: document.body,
    props: {
      organization: { name: "Acme", slug: "acme", role: "admin" as const },
      destinations: [slack],
      latest: [waiting],
      applications: [],
      environments: ["production"],
      canUseSlack: true,
      canUseEmail: true,
      ...props,
    },
    global: {
      stubs: {
        AppShell: { template: "<div><slot name='actions' /><slot /></div>" },
      },
    },
  });
}

it("shows who hears about what, and what went wrong", () => {
  const text = page().text();
  for (const part of [
    "Slack · All applications · production · High and above",
    "New incident: Timeout <b>",
    "Slack could not be reached.",
    "Attempt 2 failed",
  ]) {
    expect(text).toContain(part);
  }
  expect(text).not.toContain("Paused");
  const paused = page({
    destinations: [{ ...slack, on_opened: false }],
    canUseEmail: false,
  });
  expect(paused.text()).toContain("Paused");
  expect(paused.text()).toContain("SUZZAI_SMTP_URL");
});

it("keeps the saved webhook when a destination is edited", async () => {
  const wrapper = page();
  await wrapper.get("[aria-label='Edit On call']").trigger("click");
  await vi.waitFor(() =>
    expect(document.body.textContent).toContain("to keep the saved one"),
  );
  document.body
    .querySelector("form")
    ?.dispatchEvent(new Event("submit", { cancelable: true }));
  await vi.waitFor(() => expect(router.post).toHaveBeenCalled());
  expect(router.post).toHaveBeenCalledWith(
    "/orgs/acme/notifications/destinations/d1",
    {
      name: "On call",
      channel: "slack",
      email: "",
      webhook: "",
      application_id: null,
      environment: "production",
      min_severity: "high",
      on_opened: true,
      on_investigated: false,
    },
    expect.anything(),
  );
});
