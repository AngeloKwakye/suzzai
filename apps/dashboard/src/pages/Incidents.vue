<script setup lang="ts">
import { Link, router, usePoll } from "@inertiajs/vue3";
import { Button, Card, Checkbox, Field, Input, Select, Tag } from "vael-ui";
import { computed, ref } from "vue";
import AppShell from "../components/AppShell.vue";
import {
  formatTime,
  formatTimes,
  incidentSeverityItems,
  incidentSeverityVariant,
  incidentStatus,
} from "../format";
import type { Incident, IncidentSeverity, Organization } from "../types";

type Shown = "unresolved" | "resolved" | "ignored" | "all";

const props = defineProps<{
  organization: Organization;
  incidents: Incident[];
  more: boolean;
  isFirstPage: boolean;
  search: {
    status: Shown;
    severity: IncidentSeverity | null;
    q: string;
    mine: boolean;
  };
}>();

usePoll(15_000, { only: ["incidents", "more"] });

const statusItems: { value: Shown; label: string }[] = [
  { value: "unresolved", label: "Unresolved" },
  { value: "resolved", label: "Resolved" },
  { value: "ignored", label: "Ignored" },
  { value: "all", label: "All" },
];
const severityItems = [
  { value: "any" as const, label: "Any" },
  ...incidentSeverityItems,
];

const base = computed(() => `/orgs/${props.organization.slug}/incidents`);
const text = ref(props.search.q);

const isFiltered = computed(() => {
  const { status, severity, q, mine } = props.search;
  return status !== "unresolved" || severity !== null || q !== "" || mine;
});

/** The address of this list with some of its filters changed. */
function address(changes: Partial<typeof props.search>, before?: string) {
  const { status, severity, q, mine } = { ...props.search, ...changes };
  const query = new URLSearchParams();
  if (status !== "unresolved") query.set("status", status);
  if (severity) query.set("severity", severity);
  if (q) query.set("q", q);
  if (mine) query.set("mine", "true");
  if (before) query.set("before", before);
  return query.size ? `${base.value}?${query}` : base.value;
}

const older = computed(() => {
  const last = props.incidents.at(-1);
  return props.more && last ? address({}, last.id) : undefined;
});

function show(changes: Partial<typeof props.search>) {
  router.get(
    address({ q: text.value.trim(), ...changes }),
    {},
    { preserveState: true, preserveScroll: true },
  );
}
</script>

<template>
  <AppShell title="Incidents" :description="organization.name">
    <form class="filters" role="search" @submit.prevent="show({})">
      <Field label="Status">
        <Select
          :model-value="search.status"
          :items="statusItems"
          @update:model-value="show({ status: $event ?? 'unresolved' })"
        />
      </Field>
      <Field label="Severity">
        <Select
          :model-value="search.severity ?? 'any'"
          :items="severityItems"
          @update:model-value="
            show({ severity: !$event || $event === 'any' ? null : $event })
          "
        />
      </Field>
      <Field label="Search">
        <Input v-model="text" type="search" enterkeyhint="search" />
      </Field>
      <Button type="submit" variant="secondary">Search</Button>
      <Checkbox
        :model-value="search.mine"
        label="Assigned to me"
        @update:model-value="show({ mine: $event === true })"
      />
    </form>

    <Card>
      <ul v-if="incidents.length" class="rows">
        <li v-for="incident in incidents" :key="incident.id">
          <div>
            <Link :href="`${base}/${incident.id}`">{{ incident.title }}</Link>
            <p class="muted">
              {{ incident.application }} ({{ incident.environment }}), seen
              {{ formatTimes(incident.occurrences) }}, last on
              {{ formatTime(incident.last_seen_at) }}
            </p>
            <p class="muted">
              {{
                incident.assignee
                  ? `Assigned to ${incident.assignee}`
                  : "Not assigned"
              }}
            </p>
          </div>
          <div class="tags">
            <Tag :variant="incidentSeverityVariant[incident.severity]">
              {{ incident.severity }}
            </Tag>
            <Tag :variant="incidentStatus[incident.status].variant">
              {{ incidentStatus[incident.status].label }}
            </Tag>
          </div>
        </li>
      </ul>
      <p v-else class="muted">
        {{
          isFiltered || !isFirstPage
            ? "No incidents match."
            : "Nothing needs your attention."
        }}
      </p>
      <template v-if="older || !isFirstPage" #footer>
        <Button
          v-if="!isFirstPage"
          :as="Link"
          :href="address({})"
          variant="secondary"
          size="sm"
        >
          Newest
        </Button>
        <Button
          v-if="older"
          :as="Link"
          :href="older"
          variant="secondary"
          size="sm"
        >
          Older
        </Button>
      </template>
    </Card>
  </AppShell>
</template>

<style scoped>
.filters {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr));
  gap: 0.75rem;
  align-items: end;
}

.tags {
  display: flex;
  gap: 0.5rem;
}
</style>
