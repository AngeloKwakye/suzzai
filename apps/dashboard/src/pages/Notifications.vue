<script setup lang="ts">
import { Link, router, usePoll } from "@inertiajs/vue3";
import {
  Button,
  Card,
  Field,
  Input,
  Message,
  PasswordInput,
  Select,
  Switch,
  Tag,
  confirmAction,
} from "vael-ui";
import { computed, ref, watchEffect } from "vue";
import AppShell from "../components/AppShell.vue";
import FormDialog from "../components/FormDialog.vue";
import {
  formatTime,
  incidentSeverityItems,
  notificationStatus,
} from "../format";
import type {
  Application,
  Channel,
  Destination,
  IncidentSeverity,
  Notification,
  Organization,
} from "../types";
import { useServerForm } from "../useServerForm";

const props = defineProps<{
  organization: Organization;
  destinations: Destination[];
  latest: Notification[];
  applications: Application[];
  environments: string[];
  canUseSlack: boolean;
  canUseEmail: boolean;
}>();

const org = computed(() => `/orgs/${props.organization.slug}`);
const base = computed(() => `${org.value}/notifications/destinations`);

const poll = usePoll(2_000, { only: ["latest"] }, { autoStart: false });
watchEffect(() => {
  if (props.latest.some(({ status }) => status === "queued")) poll.start();
  else poll.stop();
});

const channelItems: { value: Channel; label: string }[] = [
  { value: "slack", label: "Slack" },
  { value: "email", label: "Email" },
];
const severityItems = incidentSeverityItems.map(({ value, label }) => ({
  value,
  label:
    value === "critical"
      ? "Critical only"
      : value === "informational"
        ? "Any severity"
        : `${label} and above`,
}));
const severityLabel = (severity: IncidentSeverity) =>
  severityItems.find(({ value }) => value === severity)?.label;

/** Stands for "no limit", because a Select needs a value to show. */
const ANY = "";
const applicationItems = computed(() => [
  { value: ANY, label: "All applications" },
  ...props.applications.map(({ id, name }) => ({ value: id, label: name })),
]);
const environmentItems = computed(() => [
  { value: ANY, label: "All environments" },
  ...props.environments.map((name) => ({ value: name, label: name })),
]);

const open = ref(false);
const editing = ref<Destination>();
const form = useServerForm(
  () => (editing.value ? `${base.value}/${editing.value.id}` : base.value),
  {
    name: "",
    channel: "slack" as Channel,
    email: "",
    webhook: "",
    application_id: ANY as string | null,
    environment: ANY as string | null,
    min_severity: "high" as IncidentSeverity,
    on_opened: true as boolean,
    on_investigated: true as boolean,
  },
  () => (open.value = false),
  (values) => ({
    ...values,
    application_id: values.application_id || null,
    environment: values.environment || null,
  }),
);
const {
  name,
  channel,
  email,
  webhook,
  application_id,
  environment,
  min_severity,
  on_opened,
  on_investigated,
} = form.model;
const formError = form.field("").error;

function add() {
  editing.value = undefined;
  form.reset();
  if (!props.canUseSlack) channel.value = "email";
  open.value = true;
}

function edit(destination: Destination) {
  editing.value = destination;
  form.reset();
  name.value = destination.name;
  channel.value = destination.channel;
  email.value = destination.email ?? "";
  application_id.value = destination.application_id ?? ANY;
  environment.value = destination.environment ?? ANY;
  min_severity.value = destination.min_severity;
  on_opened.value = destination.on_opened;
  on_investigated.value = destination.on_investigated;
  open.value = true;
}

function test(destination: Destination) {
  router.post(
    `${base.value}/${destination.id}/test`,
    {},
    { preserveScroll: true },
  );
}

async function remove(destination: Destination) {
  const { result } = confirmAction({
    title: `Remove ${destination.name}?`,
    description: "It won't be told about incidents any more.",
    confirmLabel: "Remove",
    variant: "danger",
  });
  if (await result) {
    router.delete(`${base.value}/${destination.id}`, { preserveScroll: true });
  }
}

const isPaused = (destination: Destination) =>
  !destination.on_opened && !destination.on_investigated;

function describe(destination: Destination) {
  return [
    destination.email ?? "Slack",
    destination.application ?? "All applications",
    destination.environment ?? "All environments",
    severityLabel(destination.min_severity),
  ].join(" · ");
}

function subject({ kind, title }: Notification) {
  if (kind === "test") return "Test";
  const what = {
    opened: "New incident",
    reopened: "Reopened",
    investigated: "Investigated",
  }[kind];
  return `${what}: ${title}`;
}
</script>

<template>
  <AppShell
    title="Notifications"
    description="Tell your team about incidents in Slack or by email."
  >
    <template #actions>
      <Button @click="add">Add destination</Button>
    </template>

    <Message
      v-if="!canUseSlack"
      variant="info"
      title="This server can't store Slack webhooks yet"
    >
      Set <code>SUZZAI_ENCRYPTION_KEY</code> for the server and its workers.
    </Message>
    <Message
      v-if="!canUseEmail"
      variant="info"
      title="This server can't send email yet"
    >
      Set <code>SUZZAI_SMTP_URL</code> and <code>SUZZAI_MAIL_FROM</code>.
    </Message>

    <Card title="Destinations">
      <ul v-if="destinations.length" class="rows">
        <li v-for="destination in destinations" :key="destination.id">
          <div>
            {{ destination.name }}
            <Tag v-if="isPaused(destination)" variant="muted">Paused</Tag>
            <p class="muted">{{ describe(destination) }}</p>
          </div>
          <div class="actions">
            <Button
              variant="outline"
              size="sm"
              :aria-label="`Send a test to ${destination.name}`"
              @click="test(destination)"
            >
              Send test
            </Button>
            <Button
              variant="outline"
              size="sm"
              :aria-label="`Edit ${destination.name}`"
              @click="edit(destination)"
            >
              Edit
            </Button>
            <Button
              variant="outline"
              size="sm"
              :aria-label="`Remove ${destination.name}`"
              @click="remove(destination)"
            >
              Remove
            </Button>
          </div>
        </li>
      </ul>
      <p v-else class="muted">
        Nobody is told about incidents yet. Add a Slack channel or an email
        address.
      </p>
    </Card>

    <Card v-if="latest.length" title="Latest notifications">
      <ul class="rows">
        <li v-for="item in latest" :key="item.id">
          <div>
            <Link
              v-if="item.incident_id"
              :href="`${org}/incidents/${item.incident_id}`"
            >
              {{ subject(item) }}
            </Link>
            <template v-else>{{ subject(item) }}</template>
            <p class="muted">
              {{ item.destination }}, {{ formatTime(item.created_at) }}
            </p>
            <p v-if="item.error" class="muted">
              {{ item.error }}
              <template v-if="item.status === 'queued'">
                Attempt {{ item.attempts }} failed. suzzai will try again.
              </template>
            </p>
          </div>
          <Tag :variant="notificationStatus[item.status].variant">
            {{ notificationStatus[item.status].label }}
          </Tag>
        </li>
      </ul>
    </Card>

    <FormDialog
      v-model:open="open"
      :title="editing ? 'Edit destination' : 'Add destination'"
      :submit-label="editing ? 'Save' : 'Add destination'"
      :submitting="form.submitting.value"
      :error="formError"
      @submit="form.handleSubmit"
    >
      <Field v-if="!editing" label="Send by">
        <Select v-model="channel" :items="channelItems" />
      </Field>
      <Field
        label="Name"
        description="Such as the channel or the team."
        :error="form.errors.name"
      >
        <Input v-model="name" v-bind="form.attrs.name" autocomplete="off" />
      </Field>
      <Field
        v-if="channel === 'slack'"
        label="Webhook address"
        :description="
          editing
            ? 'Leave this empty to keep the saved one.'
            : 'In Slack, create an app with an incoming webhook for the channel, and copy its address.'
        "
        :error="form.errors.webhook"
      >
        <PasswordInput
          v-model="webhook"
          v-bind="form.attrs.webhook"
          placeholder="https://hooks.slack.com/services/…"
          autocomplete="off"
        />
      </Field>
      <Field v-else label="Email address" :error="form.errors.email">
        <Input
          v-model="email"
          v-bind="form.attrs.email"
          type="email"
          autocomplete="off"
        />
      </Field>
      <Field label="Application">
        <Select v-model="application_id" :items="applicationItems" />
      </Field>
      <Field label="Environment">
        <Select v-model="environment" :items="environmentItems" />
      </Field>
      <Field label="Severity">
        <Select v-model="min_severity" :items="severityItems" />
      </Field>
      <Switch v-model="on_opened" label="When an incident opens or reopens" />
      <Switch
        v-model="on_investigated"
        label="When AI finishes an investigation"
      />
    </FormDialog>
  </AppShell>
</template>

<style scoped>
.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
}
</style>
