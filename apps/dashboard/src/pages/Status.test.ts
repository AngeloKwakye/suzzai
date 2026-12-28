import { router } from "@inertiajs/vue3";
import { mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import Status from "./Status.vue";

vi.mock("@inertiajs/vue3", () => ({
  Head: { render: () => null },
  router: { reload: vi.fn() },
}));

afterEach(() => vi.clearAllMocks());

it.each([
  ["ok", "status", "Everything is running"],
  ["migrations_pending", "alert", "Database update needed"],
  ["database_unavailable", "alert", "Database unavailable"],
] as const)("explains %s", (health, role, title) => {
  const wrapper = mount(Status, { props: { health, version: "1.2.3" } });
  expect(wrapper.get(`[role=${role}]`).text()).toContain(title);
  expect(wrapper.text()).toContain("Version 1.2.3");
});

it("reloads only the health prop", async () => {
  const wrapper = mount(Status, { props: { health: "ok", version: "1" } });
  await wrapper.get("button").trigger("click");
  expect(router.reload).toHaveBeenCalledWith(
    expect.objectContaining({ only: ["health"] }),
  );
});
