<script setup lang="ts">
import { Head, Link, router, usePage } from "@inertiajs/vue3";
import { Button, Menu } from "vael-ui";
import { computed } from "vue";
import { canManage } from "../format";
import type { SignedInProps } from "../types";

defineProps<{ title: string; description?: string }>();

const page = usePage<SignedInProps>();
const current = computed(() => page.props.organization);
const path = computed(() => page.url.split("?")[0] ?? "");

const links = computed(() => {
  if (!current.value) return [];
  const base = `/orgs/${current.value.slug}`;
  return [
    {
      label: "Applications",
      href: base,
      active:
        path.value === base || path.value.startsWith(`${base}/applications/`),
    },
    {
      label: "Incidents",
      href: `${base}/incidents`,
      active:
        path.value === `${base}/incidents` ||
        path.value.startsWith(`${base}/incidents/`),
    },
    {
      label: "Members",
      href: `${base}/members`,
      active: path.value === `${base}/members`,
    },
    ...(canManage(current.value.role)
      ? [
          {
            label: "AI",
            href: `${base}/ai`,
            active: path.value === `${base}/ai`,
          },
          {
            label: "Notifications",
            href: `${base}/notifications`,
            active: path.value === `${base}/notifications`,
          },
        ]
      : []),
  ];
});

const organizationItems = computed(() => [
  ...page.props.organizations.map(({ name, slug }) => ({
    value: slug,
    label: name,
    onSelect: () => router.visit(`/orgs/${slug}`),
  })),
  {
    value: "+new",
    label: "New organization",
    onSelect: () => router.visit("/organizations/new"),
  },
]);

const userItems = [
  {
    value: "account",
    label: "Account",
    onSelect: () => router.visit("/account"),
  },
  {
    value: "logout",
    label: "Log out",
    onSelect: () => router.post("/logout"),
  },
];
</script>

<template>
  <Head :title="title" />
  <header>
    <Menu :items="organizationItems">
      <template #trigger>
        <Button variant="outline" size="sm">
          {{ current?.name ?? "Organizations" }}
        </Button>
      </template>
    </Menu>
    <nav aria-label="Organization">
      <Button
        v-for="link in links"
        :key="link.href"
        :as="Link"
        :href="link.href"
        :aria-current="link.active ? 'page' : undefined"
        :variant="link.active ? 'secondary' : 'ghost'"
        size="sm"
      >
        {{ link.label }}
      </Button>
    </nav>
    <Menu :items="userItems" align="end">
      <template #trigger>
        <Button variant="ghost" size="sm">{{ page.props.user.name }}</Button>
      </template>
    </Menu>
  </header>
  <main>
    <div class="heading">
      <div>
        <h1>{{ title }}</h1>
        <p v-if="description">{{ description }}</p>
      </div>
      <slot name="actions" />
    </div>
    <slot />
  </main>
</template>

<style scoped>
header {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  align-items: center;
  padding: 0.75rem 1rem;
  border-bottom: 1px solid var(--ui-border);
}

nav {
  display: flex;
  flex-wrap: wrap;
  gap: 0.25rem;
  margin-inline-end: auto;
}

main {
  display: grid;
  /* Lets wide content, such as stack traces, scroll inside its card. */
  grid-template-columns: minmax(0, 1fr);
  gap: 1rem;
  max-width: 48rem;
  margin: 0 auto;
  padding: 2rem 1rem;
}

.heading {
  display: flex;
  flex-wrap: wrap;
  gap: 1rem;
  align-items: start;
  justify-content: space-between;
}

h1,
p {
  margin: 0;
  overflow-wrap: anywhere;
}

h1 {
  font-size: 1.5rem;
  line-height: 1.2;
}

p {
  color: var(--ui-text-muted);
}
</style>
