import { mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import type { Role } from "../types";
import Members from "./Members.vue";

vi.mock("@inertiajs/vue3", () => ({ router: {} }));

const person = (id: string, role: Role) => ({
  id,
  name: id,
  email: `${id}@example.com`,
  role,
  joined_at: "2026-01-01T00:00:00Z",
});

function actionsFor(role: Role) {
  const wrapper = mount(Members, {
    props: {
      user: person("me", role),
      organization: { name: "Acme", slug: "acme", role },
      members: [
        person("me", role),
        person("an-owner", "owner"),
        person("someone", "member"),
      ],
      invitations: [],
      errors: {},
    },
    global: {
      stubs: {
        AppShell: { template: "<div><slot name='actions' /><slot /></div>" },
      },
    },
  });
  return wrapper
    .findAll("button")
    .map((button) => button.attributes("aria-label") ?? button.text())
    .filter((label) => /Remove|Leave|Invite/.test(label));
}

it("offers only the actions a role allows", () => {
  const leave = "Leave this organization";
  expect(actionsFor("member")).toEqual([leave]);
  expect(actionsFor("admin")).toEqual([
    "Invite someone",
    leave,
    "Remove someone",
  ]);
  expect(actionsFor("owner")).toEqual([
    "Invite someone",
    leave,
    "Remove an-owner",
    "Remove someone",
  ]);
});
