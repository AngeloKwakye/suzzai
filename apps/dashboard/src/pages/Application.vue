<script setup lang="ts">
import { Link, router } from "@inertiajs/vue3";
import {
  Button,
  Card,
  Field,
  Input,
  Message,
  Switch,
  Tag,
  confirmAction,
} from "vael-ui";
import { computed, ref } from "vue";
import AppShell from "../components/AppShell.vue";
import FormDialog from "../components/FormDialog.vue";
import SecretDialog from "../components/SecretDialog.vue";
import { canManage, formatDate, formatTime, frameworkLabel } from "../format";
import type { ApiKey, Application, Environment, Organization } from "../types";
import { useServerForm } from "../useServerForm";

const props = defineProps<{
  organization: Organization;
  application: Application;
  environments: Environment[];
}>();

const base = computed(
  () => `/orgs/${props.organization.slug}/applications/${props.application.id}`,
);
const manages = computed(() => canManage(props.organization.role));

const isWaiting = computed(() =>
  props.environments.every((environment) => !environment.last_event_at),
);
const endpoint = window.location.origin;
const guide = computed(() => {
  const folders = {
    node: "node-sdk",
    laravel: "laravel-sdk",
    other: "contracts",
  };
  const folder = folders[props.application.framework];
  return `https://github.com/AngeloKwakye/suzzai/tree/main/packages/${folder}`;
});

const addingEnvironment = ref(false);
const environmentForm = useServerForm(
  () => `${base.value}/environments`,
  { name: "" },
  () => (addingEnvironment.value = false),
);
const { name: environmentName } = environmentForm.model;

function addEnvironment() {
  environmentForm.reset();
  addingEnvironment.value = true;
}

function setAi(environment: Environment, enabled: boolean) {
  router.post(
    `${base.value}/environments/${environment.id}/ai`,
    { enabled },
    { preserveScroll: true },
  );
}

const keyEnvironment = ref<Environment>();
const creatingKey = ref(false);
const newKey = ref<string>();
const keyForm = useServerForm(
  () => `${base.value}/environments/${keyEnvironment.value?.id}/keys`,
  { name: "" },
  (page) => {
    creatingKey.value = false;
    const { apiKey } = page.flash as { apiKey?: string };
    newKey.value = apiKey;
  },
);
const { name: keyName } = keyForm.model;

function createKey(environment: Environment) {
  keyForm.reset();
  keyEnvironment.value = environment;
  creatingKey.value = true;
}

async function revoke(key: ApiKey) {
  const { result } = confirmAction({
    title: `Revoke “${key.name}”?`,
    description:
      "Applications using this key stop reporting immediately. You can't undo this.",
    confirmLabel: "Revoke key",
    variant: "danger",
  });
  if (await result) {
    router.delete(`${base.value}/keys/${key.id}`, { preserveScroll: true });
  }
}

function keyDetails(key: ApiKey) {
  if (key.revoked_at) return `Revoked ${formatDate(key.revoked_at)}`;
  const used = key.last_used_at
    ? `last used ${formatDate(key.last_used_at)}`
    : "never used";
  return `Created ${formatDate(key.created_at)}, ${used}`;
}
</script>

<template>
  <AppShell
    :title="application.name"
    :description="frameworkLabel(application.framework)"
  >
    <template #actions>
      <div class="actions">
        <Button :as="Link" :href="`${base}/issues`">View issues</Button>
        <Button :as="Link" :href="`${base}/events`" variant="secondary">
          View events
        </Button>
        <Button v-if="manages" variant="secondary" @click="addEnvironment">
          New environment
        </Button>
      </div>
    </template>

    <Message
      v-if="isWaiting"
      variant="info"
      title="Waiting for the first event"
    >
      Create a key below, then follow the
      <a :href="guide" target="_blank" rel="noreferrer">setup guide</a>. Your
      endpoint is <code>{{ endpoint }}</code>.
    </Message>

    <Card
      v-for="environment in environments"
      :key="environment.id"
      :title="environment.name"
      :description="
        environment.last_event_at
          ? `Last event ${formatTime(environment.last_event_at)}`
          : 'No events yet'
      "
    >
      <ul v-if="environment.keys.length" class="rows">
        <li v-for="key in environment.keys" :key="key.id">
          <div>
            {{ key.name }} <code>{{ key.hint }}…</code>
            <p class="muted">{{ keyDetails(key) }}</p>
          </div>
          <Tag v-if="key.revoked_at">Revoked</Tag>
          <Button
            v-else-if="manages"
            variant="outline"
            size="sm"
            :aria-label="`Revoke ${key.name}`"
            @click="revoke(key)"
          >
            Revoke
          </Button>
        </li>
      </ul>
      <p v-else class="muted">
        No SDK keys yet. An application needs one to send events.
      </p>
      <template v-if="manages" #footer>
        <Button
          size="sm"
          variant="secondary"
          :aria-label="`Create key for ${environment.name}`"
          @click="createKey(environment)"
        >
          Create key
        </Button>
        <Switch
          size="sm"
          :model-value="environment.ai_enabled"
          :label="`AI may investigate ${environment.name}`"
          @update:model-value="setAi(environment, $event)"
        />
      </template>
    </Card>

    <FormDialog
      v-model:open="addingEnvironment"
      title="New environment"
      submit-label="Create environment"
      :submitting="environmentForm.submitting.value"
      @submit="environmentForm.handleSubmit"
    >
      <Field
        label="Name"
        description="For example, staging"
        :error="environmentForm.errors.name"
      >
        <Input
          v-model="environmentName"
          v-bind="environmentForm.attrs.name"
          autocomplete="off"
        />
      </Field>
    </FormDialog>

    <FormDialog
      v-model:open="creatingKey"
      :title="`New key for ${keyEnvironment?.name}`"
      submit-label="Create key"
      :submitting="keyForm.submitting.value"
      @submit="keyForm.handleSubmit"
    >
      <Field
        label="Name"
        description="Says where the key is used, for example web servers"
        :error="keyForm.errors.name"
      >
        <Input
          v-model="keyName"
          v-bind="keyForm.attrs.name"
          autocomplete="off"
        />
      </Field>
    </FormDialog>

    <SecretDialog
      v-model="newKey"
      title="Copy your key now"
      description="You can't see it again after closing this window."
      label="SDK key"
    />
  </AppShell>
</template>

<style scoped>
.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
}
</style>
