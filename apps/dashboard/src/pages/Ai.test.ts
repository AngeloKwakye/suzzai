import { router } from "@inertiajs/vue3";
import { mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import InvestigationCard from "../components/InvestigationCard.vue";
import type { AiSettings, Investigation } from "../types";
import Ai from "./Ai.vue";

vi.mock("@inertiajs/vue3", () => ({
  Link: { props: ["href"], template: "<a :href='href'><slot /></a>" },
  router: { post: vi.fn(), delete: vi.fn() },
}));

afterEach(() => vi.clearAllMocks());

const organization = { name: "Acme", slug: "acme", role: "admin" as const };
const failed: Investigation = {
  id: "1",
  trigger: "opened",
  requested_by: null,
  status: "failed",
  provider: "anthropic",
  model: "claude-opus-5-6",
  result: null,
  error: "The AI provider rejected the API key",
  created_at: "2026-01-01T00:00:00Z",
  completed_at: "2026-01-01T00:00:01Z",
  available_events: [],
};
const completed: Investigation = {
  ...failed,
  id: "2",
  trigger: "requested",
  requested_by: "Ada",
  status: "completed",
  error: null,
  result: {
    summary: "Payments <b>fail</b>.",
    severity: "critical",
    probable_cause: { description: "The disk is full", confidence: 0.72 },
    evidence: [
      { event_id: "e1", explanation: "Could not write" },
      { event_id: "e2", explanation: "Same before" },
    ],
    affected_components: ["payments"],
    recommended_actions: [{ description: "Free some space", risk: "low" }],
    limitations: ["No source code"],
  },
  available_events: ["e1"],
};

function card(investigations: Investigation[], props = {}) {
  return mount(InvestigationCard, {
    props: {
      organization,
      incident: "/orgs/acme/incidents/i1",
      events: "/orgs/acme/applications/a1/events",
      investigations,
      hasAi: true,
      canInvestigate: true,
      ...props,
    },
  });
}

it("shows what the model concluded and links to its evidence", async () => {
  const wrapper = card([completed, failed]);
  for (const text of [
    "Requested by Ada",
    // As text, not as HTML.
    "Payments <b>fail</b>.",
    "72%",
    "its own estimate",
    "Free some space",
    "No source code",
    "(event deleted)",
  ]) {
    expect(wrapper.text()).toContain(text);
  }
  const links = wrapper.findAll("a").map((link) => link.attributes("href"));
  expect(links).toEqual(["/orgs/acme/applications/a1/events/e1"]);

  await wrapper.get("footer button, .ui-card-footer button").trigger("click");
  expect(router.post).toHaveBeenCalledWith(
    "/orgs/acme/incidents/i1/investigations",
    {},
    expect.anything(),
  );
});

it("explains why there is no result", () => {
  expect(card([failed]).text()).toContain("rejected the API key");
  const running = card([{ ...failed, status: "running", error: null }]);
  expect(running.text()).toContain("Investigating…");
  expect(running.text()).not.toContain("Investigate again");
  expect(card([]).text()).toContain("Nobody has investigated");
  const setUp = card([], { hasAi: false });
  expect(setUp.get("a").attributes("href")).toBe("/orgs/acme/ai");
  expect(setUp.find("button").exists()).toBe(false);
});

it("says when the saved key is kept", async () => {
  const settings: AiSettings = {
    provider: "openai_compatible",
    model: "tiny",
    base_url: "http://localhost:11434/v1",
    key_hint: "6789",
    automatic: true,
    daily_limit: 50,
  };
  const wrapper = mount(Ai, {
    props: {
      organization,
      settings,
      usage: { today: 3, input_tokens: 12000, output_tokens: 900 },
      canStoreKeys: true,
    },
    global: { stubs: { AppShell: { template: "<div><slot /></div>" } } },
  });
  expect(wrapper.text()).toContain("ends in 6789");
  await wrapper.get("input[placeholder^=http]").setValue("http://other/v1");
  expect(wrapper.text()).not.toContain("ends in 6789");

  await wrapper.get("form").trigger("submit");
  await vi.waitFor(() => expect(router.post).toHaveBeenCalled());
  expect(router.post).toHaveBeenCalledWith(
    "/orgs/acme/ai",
    {
      ...settings,
      base_url: "http://other/v1",
      api_key: "",
      key_hint: undefined,
    },
    expect.anything(),
  );
});
