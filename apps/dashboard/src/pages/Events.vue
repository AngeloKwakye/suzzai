<script setup lang="ts">
import { Link } from "@inertiajs/vue3";
import { Button, Card, Tag } from "vael-ui";
import { computed } from "vue";
import AppShell from "../components/AppShell.vue";
import { formatTime, severityVariant } from "../format";
import type { Application, EventSummary, Organization } from "../types";

const props = defineProps<{
  organization: Organization;
  application: Application;
  events: EventSummary[];
  more: boolean;
  isFirstPage: boolean;
}>();

const application = computed(
  () => `/orgs/${props.organization.slug}/applications/${props.application.id}`,
);
const base = computed(() => `${application.value}/events`);
const older = computed(() => {
  const last = props.events.at(-1);
  return props.more && last ? `${base.value}?before=${last.id}` : undefined;
});
</script>

<template>
  <AppShell title="Events" :description="props.application.name">
    <template #actions>
      <Button :as="Link" :href="application" variant="secondary">
        Back to application
      </Button>
    </template>

    <Card>
      <ul v-if="events.length" class="rows">
        <li v-for="event in events" :key="event.id">
          <div>
            <Link :href="`${base}/${event.id}`">{{ event.title }}</Link>
            <p class="muted">
              {{ event.environment }}, {{ formatTime(event.received_at) }}
            </p>
          </div>
          <Tag :variant="severityVariant[event.severity]">
            {{ event.severity }}
          </Tag>
        </li>
      </ul>
      <p v-else class="muted">
        {{ isFirstPage ? "No events yet." : "No older events." }}
      </p>
      <template v-if="older || !isFirstPage" #footer>
        <Button
          v-if="!isFirstPage"
          :as="Link"
          :href="base"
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
