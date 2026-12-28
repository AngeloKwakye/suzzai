<script setup lang="ts">
import { Link } from "@inertiajs/vue3";
import { Button, Field, Input, Message, PasswordInput } from "vael-ui";
import CenteredPage from "../components/CenteredPage.vue";
import type { Offer } from "../types";
import { useServerForm } from "../useServerForm";

const props = defineProps<{
  offer: Offer | null;
  invite: string | null;
  canRegister: boolean;
}>();

const { model, errors, attrs, field, handleSubmit, submitting } = useServerForm(
  "/login",
  {
    email: props.offer?.email ?? "",
    password: "",
    invite: props.invite,
  },
);
const { email, password } = model;
const formError = field("");
</script>

<template>
  <CenteredPage
    title="Log in"
    :description="offer ? `To join ${offer.organization}` : undefined"
  >
    <form novalidate class="form" @submit="handleSubmit">
      <Message v-if="formError.error" variant="error" appearance="bare">
        {{ formError.error }}
      </Message>
      <Field label="Email" :error="errors.email">
        <Input
          v-model="email"
          v-bind="attrs.email"
          type="email"
          autocomplete="username"
        />
      </Field>
      <Field label="Password" :error="errors.password">
        <PasswordInput
          v-model="password"
          v-bind="attrs.password"
          autocomplete="current-password"
        />
      </Field>
      <Button type="submit" :loading="submitting">Log in</Button>
      <Button
        v-if="canRegister || invite"
        :as="Link"
        :href="invite ? `/register?invite=${invite}` : '/register'"
        variant="link"
      >
        Create an account
      </Button>
    </form>
  </CenteredPage>
</template>
