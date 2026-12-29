<script setup lang="ts">
import { Link } from "@inertiajs/vue3";
import { Button, Card, Tag } from "vael-ui";
import { computed } from "vue";
import AppShell from "../components/AppShell.vue";
import { formatTime, severityVariant } from "../format";
import type { Application, EventDetail, Organization } from "../types";

const props = defineProps<{
  organization: Organization;
  application: Application;
  event: EventDetail;
}>();

const payload = computed(() => props.event.payload);

const details = computed(() => {
  const { service, sdk, request, job, user } = payload.value;
  const rows: [label: string, value: string | number | undefined][] = [
    ["Environment", props.event.environment],
    ["Happened", formatTime(props.event.occurred_at)],
    ["Received", formatTime(props.event.received_at)],
    ["Request", request && `${request.method} ${request.path}`],
    ["Request ID", request?.request_id],
    ["Job", job?.name],
    ["Queue", job?.queue],
    ["Attempts", job?.attempts],
    ["User ID", user?.id],
    ["Service", service.name],
    ["Release", service.version],
    ["Runtime", service.runtime],
    ["Framework", service.framework],
    ["SDK", `${sdk.name} ${sdk.version}`],
  ];
  return rows.filter(([, value]) => value !== undefined);
});
</script>

<template>
  <AppShell :title="event.title" :description="application.name">
    <template #actions>
      <Button
        :as="Link"
        :href="`/orgs/${organization.slug}/applications/${application.id}/events`"
        variant="secondary"
      >
        All events
      </Button>
    </template>

    <Card title="Details">
      <Tag :variant="severityVariant[event.severity]">{{ event.severity }}</Tag>
      <dl>
        <template v-for="[label, value] in details" :key="label">
          <dt>{{ label }}</dt>
          <dd>{{ value }}</dd>
        </template>
      </dl>
    </Card>

    <Card v-if="payload.message" title="Message">
      <pre tabindex="0">{{ payload.message }}</pre>
    </Card>

    <Card v-if="payload.exception" :title="payload.exception.type">
      <pre tabindex="0">{{
        payload.exception.stack_trace ?? payload.exception.message
      }}</pre>
    </Card>

    <Card v-if="payload.tags" title="Tags">
      <dl>
        <template v-for="(value, name) in payload.tags" :key="name">
          <dt>{{ name }}</dt>
          <dd>{{ value }}</dd>
        </template>
      </dl>
    </Card>
  </AppShell>
</template>

<style scoped>
dl {
  display: grid;
  grid-template-columns: minmax(6rem, max-content) 1fr;
  gap: 0.25rem 1.5rem;
  margin: 0;
}

dt {
  color: var(--ui-text-muted);
}

dd {
  min-width: 0;
  margin: 0;
  overflow-wrap: anywhere;
}

pre {
  max-height: 32rem;
  margin: 0;
  overflow: auto;
  font-size: 0.8125rem;
}
</style>
