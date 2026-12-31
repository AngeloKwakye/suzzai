<script setup lang="ts">
import { Link, router, usePoll } from "@inertiajs/vue3";
import {
  Button,
  Card,
  Field,
  Message,
  Select,
  Tag,
  Textarea,
  Timeline,
} from "vael-ui";
import { computed, ref, watchEffect } from "vue";
import AppShell from "../components/AppShell.vue";
import EventCards from "../components/EventCards.vue";
import FormDialog from "../components/FormDialog.vue";
import InvestigationCard from "../components/InvestigationCard.vue";
import {
  formatTime,
  formatTimes,
  incidentSeverityItems,
  incidentSeverityVariant,
  incidentStatus,
} from "../format";
import type {
  Activity,
  EventDetail,
  Incident,
  IncidentSeverity,
  IncidentStatus,
  Investigation,
  Member,
  Organization,
} from "../types";
import { useServerForm } from "../useServerForm";

const props = defineProps<{
  organization: Organization;
  incident: Incident;
  issueId: string;
  nextStatuses: IncidentStatus[];
  latestEvent: EventDetail | null;
  activity: Activity[];
  investigations: Investigation[];
  hasAi: boolean;
  members: Member[];
  errors: { form?: string; investigation?: string };
}>();

const only = [
  "incident",
  "nextStatuses",
  "latestEvent",
  "activity",
  "investigations",
];
usePoll(15_000, { only });
const investigationPoll = usePoll(2_000, { only }, { autoStart: false });
watchEffect(() => {
  const isActive = props.investigations.some(({ status }) =>
    ["queued", "running"].includes(status),
  );
  if (isActive) investigationPoll.start();
  else investigationPoll.stop();
});

const org = computed(() => `/orgs/${props.organization.slug}`);
const base = computed(() => `${org.value}/incidents/${props.incident.id}`);
const application = computed(
  () => `${org.value}/applications/${props.incident.application_id}`,
);

const actions: Record<IncidentStatus, string> = {
  acknowledged: "Acknowledge",
  investigating: "Start investigating",
  resolved: "Resolve",
  ignored: "Ignore",
  open: "Reopen",
};

const NOBODY = "nobody";
const assigneeItems = computed(() => [
  { value: NOBODY, label: "Nobody" },
  ...props.members.map(({ id, name }) => ({ value: id, label: name })),
]);

const resolving = ref(false);
const resolveForm = useServerForm(
  () => `${base.value}/status`,
  { status: "resolved", note: "" },
  () => (resolving.value = false),
);
const { note } = resolveForm.model;
const formError = resolveForm.field("").error;

function setStatus(status: IncidentStatus) {
  if (status === "resolved") {
    resolveForm.reset();
    resolving.value = true;
  } else {
    save("status", { status });
  }
}

function setSeverity(severity: IncidentSeverity | null | undefined) {
  if (severity && severity !== props.incident.severity) {
    save("severity", { severity });
  }
}

function assign(value: string | null | undefined) {
  const id = !value || value === NOBODY ? null : value;
  if (id !== props.incident.assignee_id) save("assignee", { assignee_id: id });
}

function save(what: string, data: Record<string, string | null>) {
  router.post(`${base.value}/${what}`, data, { preserveScroll: true });
}

function describe({ kind, data, actor }: Activity) {
  const who = actor ?? "Someone who left";
  const label = (status = "") =>
    status in incidentStatus
      ? incidentStatus[status as IncidentStatus].label.toLowerCase()
      : status;
  switch (kind) {
    case "opened":
      return "suzzai opened this incident";
    case "reopened":
      return "suzzai reopened it because the problem returned";
    case "assigned":
      return data.name
        ? `${who} assigned it to ${data.name}`
        : `${who} removed the assignee`;
    case "investigation_requested":
      return `${who} asked AI to investigate`;
    case "investigation_completed":
      return "AI finished an investigation";
    case "notification_sent":
      return `suzzai notified ${data.name}`;
    case "notification_failed":
      return `suzzai could not notify ${data.name}`;
    case "severity_changed":
      return `${who} changed the severity from ${data.from} to ${data.to}`;
    case "status_changed":
      return data.to === "open"
        ? `${who} reopened it`
        : `${who} marked it as ${label(data.to)}`;
    default:
      return kind;
  }
}
</script>

<template>
  <AppShell
    :title="incident.title"
    :description="`${incident.application} (${incident.environment})`"
  >
    <Message v-if="errors.form && !resolving" variant="error">
      {{ errors.form }}
    </Message>

    <Card>
      <div class="bar">
        <Tag :variant="incidentStatus[incident.status].variant">
          {{ incidentStatus[incident.status].label }}
        </Tag>
        <Tag :variant="incidentSeverityVariant[incident.severity]">
          {{ incident.severity }}
        </Tag>
      </div>
      <p>
        Seen {{ formatTimes(incident.occurrences) }}, last on
        {{ formatTime(incident.last_seen_at) }}. Detected on
        {{ formatTime(incident.detected_at) }}.
      </p>
      <div class="fields">
        <Field label="Assigned to">
          <Select
            :model-value="incident.assignee_id ?? NOBODY"
            :items="assigneeItems"
            @update:model-value="assign"
          />
        </Field>
        <Field label="Severity">
          <Select
            :model-value="incident.severity"
            :items="incidentSeverityItems"
            @update:model-value="setSeverity"
          />
        </Field>
      </div>
      <template #footer>
        <div class="bar">
          <Button
            v-for="status in nextStatuses"
            :key="status"
            size="sm"
            :variant="status === 'resolved' ? 'primary' : 'secondary'"
            @click="setStatus(status)"
          >
            {{ actions[status] }}
          </Button>
        </div>
      </template>
    </Card>

    <InvestigationCard
      :organization="organization"
      :incident="base"
      :events="`${application}/events`"
      :investigations="investigations"
      :has-ai="hasAi"
      :can-investigate="!!latestEvent"
      :error="errors.investigation"
    />

    <EventCards v-if="latestEvent" title="Latest event" :event="latestEvent" />
    <Card v-else title="Latest event">
      <p class="muted">
        The events have been deleted because of their age. The incident is kept.
      </p>
    </Card>
    <div class="bar">
      <Button
        :as="Link"
        :href="`${application}/events?issue=${issueId}`"
        variant="secondary"
        size="sm"
      >
        All events of this issue
      </Button>
      <Button :as="Link" :href="application" variant="secondary" size="sm">
        View application
      </Button>
    </div>

    <Card title="Timeline">
      <Timeline :items="activity" :item-key="(item) => item.id">
        <template #item="{ item }">
          {{ describe(item) }}
          <p v-if="item.data.note" class="note">{{ item.data.note }}</p>
          <p class="muted">{{ formatTime(item.created_at) }}</p>
        </template>
      </Timeline>
    </Card>

    <FormDialog
      v-model:open="resolving"
      title="Resolve incident"
      description="If the problem returns, suzzai reopens this incident or opens a new one."
      submit-label="Resolve incident"
      :submitting="resolveForm.submitting.value"
      :error="formError"
      @submit="resolveForm.handleSubmit"
    >
      <Field
        label="What fixed it?"
        description="Optional. It helps whoever sees this problem next."
        :error="resolveForm.errors.note"
      >
        <Textarea v-model="note" v-bind="resolveForm.attrs.note" auto-grow />
      </Field>
    </FormDialog>
  </AppShell>
</template>

<style scoped>
p {
  margin: 0;
}

.bar {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.fields {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(12rem, 1fr));
  gap: 1rem;
  margin-top: 1rem;
}

.bar + p {
  margin-top: 0.75rem;
}

.note {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
</style>
