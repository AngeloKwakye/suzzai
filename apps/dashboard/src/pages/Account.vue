<script setup lang="ts">
import { Button, Card, Field, PasswordInput, toast } from "vael-ui";
import AppShell from "../components/AppShell.vue";
import type { User } from "../types";
import { useServerForm } from "../useServerForm";

defineProps<{ user: User }>();

const form = useServerForm(
  "/account/password",
  { current: "", password: "" },
  () => {
    form.reset();
    toast("Password changed");
  },
);
const { errors, attrs, handleSubmit, submitting } = form;
const { current, password } = form.model;
</script>

<template>
  <AppShell title="Account" :description="user.email">
    <Card
      title="Change password"
      description="This logs you out on your other devices."
    >
      <form novalidate class="form" @submit="handleSubmit">
        <!-- Tells password managers which account this is. -->
        <input type="text" autocomplete="username" :value="user.email" hidden />
        <Field label="Current password" :error="errors.current">
          <PasswordInput
            v-model="current"
            v-bind="attrs.current"
            autocomplete="current-password"
          />
        </Field>
        <Field
          label="New password"
          description="At least 10 characters"
          :error="errors.password"
        >
          <PasswordInput
            v-model="password"
            v-bind="attrs.password"
            autocomplete="new-password"
          />
        </Field>
        <Button type="submit" :loading="submitting">Change password</Button>
      </form>
    </Card>
  </AppShell>
</template>
