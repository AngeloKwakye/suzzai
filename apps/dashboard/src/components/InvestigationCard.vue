<script setup lang="ts">
import { Link, router } from "@inertiajs/vue3";
import { Button, Card, Loader, Message, Select, Tag } from "vael-ui";
import { computed, ref } from "vue";
import {
  canManage,
  formatTime,
  incidentSeverityVariant,
  riskVariant,
} from "../format";
import type { Investigation, Organization } from "../types";

const props = defineProps<{
  organization: Organization;
  /** The incident's path. */
  incident: string;
  /** The path of the application's events. */
  events: string;
  /** Newest first. */
  investigations: Investigation[];
  hasAi: boolean;
  canInvestigate: boolean;
  error?: string;
}>();

const chosen = ref<string>();
const shown = computed(
  () =>
    props.investigations.find(({ id }) => id === chosen.value) ??
    props.investigations[0],
);
const result = computed(() => shown.value?.result);
const isActive = computed(() =>
  props.investigations.some(({ status }) =>
    ["queued", "running"].includes(status),
  ),
);

const reasons = {
  opened: "Started when the incident opened",
  reopened: "Started when the problem returned",
  critical: "Started by a critical event",
} as const;
const reason = computed(() => {
  if (!shown.value) return undefined;
  const { trigger, requested_by, created_at } = shown.value;
  const start =
    trigger === "requested"
      ? `Requested by ${requested_by ?? "someone who left"}`
      : reasons[trigger];
  return `${start} on ${formatTime(created_at)}`;
});

const items = computed(() =>
  props.investigations.map(({ id, created_at }) => ({
    value: id,
    label: formatTime(created_at),
  })),
);

const starting = ref(false);
function investigate() {
  router.post(
    `${props.incident}/investigations`,
    {},
    {
      preserveScroll: true,
      onStart: () => (starting.value = true),
      onSuccess: () => (chosen.value = undefined),
      onFinish: () => (starting.value = false),
    },
  );
}

const isAvailable = (event: string) =>
  shown.value?.available_events.includes(event);
</script>

<template>
  <Card title="AI investigation" :description="reason">
    <div class="content">
      <Message v-if="error" variant="error">{{ error }}</Message>

      <Select
        v-if="investigations.length > 1"
        :model-value="shown?.id"
        :items="items"
        aria-label="Investigation"
        size="sm"
        @update:model-value="chosen = $event ?? undefined"
      />

      <p v-if="!shown && hasAi" class="muted">
        Nobody has investigated this incident yet.
      </p>
      <p v-else-if="!shown" class="muted">
        AI can look at the events of an incident and explain the probable cause.
        <template v-if="canManage(organization.role)">
          <Link :href="`/orgs/${organization.slug}/ai`">Set it up</Link> to use
          it.
        </template>
        <template v-else>Ask an admin to set it up.</template>
      </p>

      <template v-else-if="shown.status === 'failed'">
        <Message variant="warning" title="The investigation failed">
          {{ shown.error }}
        </Message>
      </template>

      <template v-else-if="!result">
        <p class="progress"><Loader label="Working" /> Investigating…</p>
        <p v-if="shown.error" class="muted">Trying again. {{ shown.error }}</p>
      </template>

      <template v-else>
        <p>{{ result.summary }}</p>

        <section>
          <h3>Probable cause</h3>
          <p>{{ result.probable_cause.description }}</p>
          <p class="muted">
            The model puts its confidence at
            {{ Math.round(result.probable_cause.confidence * 100) }}%. That is
            its own estimate, not a measured probability.
          </p>
        </section>

        <section>
          <h3>Evidence</h3>
          <ul>
            <li v-for="(item, i) in result.evidence" :key="i">
              {{ item.explanation }}
              <Link
                v-if="isAvailable(item.event_id)"
                :href="`${events}/${item.event_id}`"
                >View event</Link
              >
              <span v-else class="muted">(event deleted)</span>
            </li>
          </ul>
        </section>

        <section v-if="result.recommended_actions.length">
          <h3>What you can do</h3>
          <ol>
            <li v-for="(action, i) in result.recommended_actions" :key="i">
              {{ action.description }}
              <Tag size="sm" :variant="riskVariant[action.risk]">
                {{ action.risk }} risk
              </Tag>
            </li>
          </ol>
        </section>

        <section v-if="result.affected_components.length">
          <h3>Affected components</h3>
          <p>{{ result.affected_components.join(", ") }}</p>
        </section>

        <section v-if="result.limitations.length">
          <h3>What the model could not see</h3>
          <ul>
            <li v-for="(item, i) in result.limitations" :key="i">{{ item }}</li>
          </ul>
        </section>

        <p class="muted">
          Suggested severity:
          <Tag size="sm" :variant="incidentSeverityVariant[result.severity]">
            {{ result.severity }}
          </Tag>
          Written by {{ shown.model }}. AI can be wrong, so check it before you
          act.
        </p>
      </template>
    </div>

    <template v-if="hasAi && canInvestigate && !isActive" #footer>
      <Button
        size="sm"
        variant="secondary"
        :loading="starting"
        @click="investigate"
      >
        {{ investigations.length ? "Investigate again" : "Investigate" }}
      </Button>
    </template>
  </Card>
</template>

<style scoped>
.content,
section {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 0.5rem;
  overflow-wrap: anywhere;
}

.content {
  gap: 1rem;
}

h3,
p,
ul,
ol {
  margin: 0;
}

h3 {
  font-size: 0.875rem;
}

ul,
ol {
  display: grid;
  gap: 0.375rem;
  padding-inline-start: 1.25rem;
}

section p,
.content > p {
  white-space: pre-line;
}

.progress {
  display: flex;
  gap: 0.5rem;
  align-items: center;
}
</style>
