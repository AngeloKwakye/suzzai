<script setup lang="ts">
import { Link } from "@inertiajs/vue3";
import { Button, Card, Tag } from "vael-ui";
import { computed } from "vue";
import AppShell from "../components/AppShell.vue";
import { formatTime, formatTimes, incidentStatus } from "../format";
import type { Application, Issue, Organization } from "../types";

const props = defineProps<{
  organization: Organization;
  application: Application;
  issues: Issue[];
}>();

const org = computed(() => `/orgs/${props.organization.slug}`);
const base = computed(
  () => `${org.value}/applications/${props.application.id}`,
);

const href = (issue: Issue) =>
  issue.incident_id
    ? `${org.value}/incidents/${issue.incident_id}`
    : `${base.value}/events?issue=${issue.id}`;
</script>

<template>
  <AppShell title="Issues" :description="application.name">
    <template #actions>
      <Button :as="Link" :href="base" variant="secondary">
        Back to application
      </Button>
    </template>

    <Card
      title="Most recent"
      description="Errors with the same cause are one issue. Warnings are listed here too, but don't open an incident."
    >
      <ul v-if="issues.length" class="rows">
        <li v-for="issue in issues" :key="issue.id">
          <div>
            <Link :href="href(issue)">{{ issue.title }}</Link>
            <p class="muted">
              {{ issue.environment }}, seen
              {{ formatTimes(issue.occurrences) }}, last on
              {{ formatTime(issue.last_seen_at) }}
            </p>
          </div>
          <Tag
            v-if="issue.incident_status"
            :variant="incidentStatus[issue.incident_status].variant"
          >
            {{ incidentStatus[issue.incident_status].label }}
          </Tag>
        </li>
      </ul>
      <p v-else class="muted">No issues yet.</p>
    </Card>
  </AppShell>
</template>
