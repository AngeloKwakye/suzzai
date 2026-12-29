<script setup lang="ts">
import { router } from "@inertiajs/vue3";
import {
  Button,
  Card,
  Field,
  Input,
  InputNumber,
  Message,
  PasswordInput,
  Select,
  Switch,
  confirmAction,
} from "vael-ui";
import { computed } from "vue";
import AppShell from "../components/AppShell.vue";
import { aiProviders, formatNumber } from "../format";
import type { AiProvider, AiSettings, AiUsage, Organization } from "../types";
import { useServerForm } from "../useServerForm";

const props = defineProps<{
  organization: Organization;
  settings: AiSettings | null;
  usage: AiUsage;
  canStoreKeys: boolean;
}>();

const path = computed(() => `/orgs/${props.organization.slug}/ai`);

const form = useServerForm(
  () => path.value,
  {
    provider: (props.settings?.provider ?? "anthropic") as AiProvider,
    model: props.settings?.model ?? aiProviders.anthropic.model,
    base_url: props.settings?.base_url ?? "",
    api_key: "",
    automatic: props.settings?.automatic ?? true,
    daily_limit: (props.settings?.daily_limit ?? 50) as number | null,
  },
  () => (api_key.value = ""),
);
const { provider, model, base_url, api_key, automatic, daily_limit } =
  form.model;

const providerItems = Object.entries(aiProviders).map(([value, { label }]) => ({
  value: value as AiProvider,
  label,
}));
const isCompatible = computed(() => provider.value === "openai_compatible");

function setProvider(value: AiProvider | null | undefined) {
  if (!value || value === provider.value) return;
  provider.value = value;
  model.value =
    value === props.settings?.provider
      ? props.settings.model
      : aiProviders[value].model;
}

/** The server only keeps the key while it is used in the same place. */
const keepsKey = computed(
  () =>
    props.settings?.key_hint != null &&
    props.settings.provider === provider.value &&
    (!isCompatible.value || props.settings.base_url === base_url.value),
);
const keyDescription = computed(() => {
  if (keepsKey.value) {
    const { key_hint } = props.settings ?? {};
    const which = key_hint ? `the key that ends in ${key_hint}` : "the key";
    return `Leave this empty to keep ${which}.`;
  }
  return isCompatible.value
    ? "Leave this empty if the server needs none, like Ollama."
    : "It is stored encrypted, and never shown again.";
});

async function remove() {
  const { result } = confirmAction({
    title: "Turn off AI investigation?",
    description:
      "This deletes the settings and the API key. Finished investigations are kept.",
    confirmLabel: "Turn off",
    variant: "danger",
  });
  if (await result) router.delete(path.value);
}
</script>

<template>
  <AppShell
    title="AI investigation"
    description="A model that you choose looks at new incidents and explains what probably went wrong."
  >
    <Message
      v-if="!canStoreKeys"
      variant="warning"
      title="This server can't store API keys yet"
    >
      Set <code>SUZZAI_ENCRYPTION_KEY</code> for the server and its workers.
      Until then, only models that need no key work.
    </Message>

    <Card title="What the model receives">
      <p>
        For each investigation, suzzai sends up to five events of the incident:
        the error, its stack trace, the request's method and path, the job, tags
        and versions. It adds the names of the application and environment,
        notes from earlier resolutions and the titles of other problems at that
        time.
      </p>
      <p>
        Passwords, tokens and email addresses are removed first, and user IDs
        are left out. The provider's own terms decide what happens to the data
        there. You can turn AI off for a single environment on its application's
        page.
      </p>
    </Card>

    <Card title="Model">
      <form novalidate class="form" @submit="form.handleSubmit">
        <Field label="Provider" :error="form.errors.provider">
          <Select
            :model-value="provider"
            :items="providerItems"
            @update:model-value="setProvider"
          />
        </Field>
        <Field
          v-if="isCompatible"
          label="Address"
          description="Of the API, up to and including /v1. The worker has to reach it."
          :error="form.errors.base_url"
        >
          <Input
            v-model="base_url"
            v-bind="form.attrs.base_url"
            placeholder="http://host.docker.internal:11434/v1"
            autocomplete="off"
          />
        </Field>
        <Field
          label="Model"
          description="Its exact name at the provider."
          :error="form.errors.model"
        >
          <Input v-model="model" v-bind="form.attrs.model" autocomplete="off" />
        </Field>
        <Field
          label="API key"
          :description="keyDescription"
          :error="form.errors.api_key"
        >
          <PasswordInput
            v-model="api_key"
            v-bind="form.attrs.api_key"
            autocomplete="off"
          />
        </Field>
        <Field
          label="Investigations per 24 hours"
          description="At most. This limits what the provider can charge you."
          :error="form.errors.daily_limit"
        >
          <InputNumber
            v-model="daily_limit"
            v-bind="form.attrs.daily_limit"
            :min="1"
            :max="1000"
          />
        </Field>
        <Switch
          v-model="automatic"
          label="Investigate new incidents automatically"
        />
        <div class="actions">
          <Button type="submit" :loading="form.submitting.value">Save</Button>
          <Button v-if="settings" variant="outline" @click="remove">
            Turn off
          </Button>
        </div>
      </form>
    </Card>

    <Card title="Usage">
      <p>
        {{ formatNumber(usage.today) }} investigations in the last 24 hours. In
        the last 30 days, they used {{ formatNumber(usage.input_tokens) }} input
        tokens and {{ formatNumber(usage.output_tokens) }} output tokens.
      </p>
    </Card>
  </AppShell>
</template>

<style scoped>
p {
  margin: 0;
}

p + p {
  margin-top: 0.75rem;
}

.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
}
</style>
