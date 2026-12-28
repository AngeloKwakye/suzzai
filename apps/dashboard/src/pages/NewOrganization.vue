<script setup lang="ts">
import { Button, Card, Field, Input } from "vael-ui";
import AppShell from "../components/AppShell.vue";
import { useServerForm } from "../useServerForm";

const { model, errors, attrs, handleSubmit, submitting } = useServerForm(
  "/organizations/new",
  { name: "" },
);
const { name } = model;
</script>

<template>
  <AppShell
    title="New organization"
    description="An organization holds your applications and the people who work on them."
  >
    <Card>
      <form novalidate class="form" @submit="handleSubmit">
        <Field label="Name" :error="errors.name">
          <Input
            v-model="name"
            v-bind="attrs.name"
            autocomplete="organization"
          />
        </Field>
        <Button type="submit" :loading="submitting">Create organization</Button>
      </form>
    </Card>
  </AppShell>
</template>
