<script setup lang="ts">
import { Link } from "@inertiajs/vue3";
import { Button, Card, Field, Input, Select, Tag } from "vael-ui";
import { computed, ref } from "vue";
import AppShell from "../components/AppShell.vue";
import FormDialog from "../components/FormDialog.vue";
import { canManage, frameworkItems, frameworkLabel } from "../format";
import type { Application, Framework, Organization } from "../types";
import { useServerForm } from "../useServerForm";

const props = defineProps<{
  organization: Organization;
  applications: Application[];
}>();

const base = computed(() => `/orgs/${props.organization.slug}`);
const manages = computed(() => canManage(props.organization.role));

const creating = ref(false);
const { model, errors, attrs, handleSubmit, submitting, reset } = useServerForm(
  () => base.value,
  { name: "", framework: "node" as Framework },
);
const { name, framework } = model;

function create() {
  reset();
  creating.value = true;
}
</script>

<template>
  <AppShell title="Applications" :description="organization.name">
    <template v-if="manages && applications.length" #actions>
      <Button @click="create">New application</Button>
    </template>

    <Card v-if="applications.length">
      <ul class="rows">
        <li v-for="application in applications" :key="application.id">
          <Link :href="`${base}/applications/${application.id}`">
            {{ application.name }}
          </Link>
          <Tag>{{ frameworkLabel(application.framework) }}</Tag>
        </li>
      </ul>
    </Card>
    <Card
      v-else
      title="No applications yet"
      :description="
        manages
          ? 'Add the first application you want to monitor.'
          : 'An owner or admin can add one.'
      "
    >
      <Button v-if="manages" @click="create">New application</Button>
    </Card>

    <FormDialog
      v-model:open="creating"
      title="New application"
      description="It starts with a production environment."
      submit-label="Create application"
      :submitting="submitting"
      @submit="handleSubmit"
    >
      <Field label="Name" :error="errors.name">
        <Input v-model="name" v-bind="attrs.name" autocomplete="off" />
      </Field>
      <Field label="Framework" :error="errors.framework">
        <Select
          v-model="framework"
          v-bind="attrs.framework"
          :items="frameworkItems"
        />
      </Field>
    </FormDialog>
  </AppShell>
</template>
