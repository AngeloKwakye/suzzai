<script setup lang="ts">
import { Link } from "@inertiajs/vue3";
import { Button, Field, Input, Message, PasswordInput } from "vael-ui";
import CenteredPage from "../components/CenteredPage.vue";
import type { Offer } from "../types";
import { useServerForm } from "../useServerForm";

const props = defineProps<{
  open: boolean;
  offer: Offer | null;
  invite: string | null;
}>();

const { model, errors, attrs, field, handleSubmit, submitting } = useServerForm(
  "/register",
  {
    name: "",
    email: props.offer?.email ?? "",
    password: "",
    invite: props.invite,
  },
);
const { name, email, password } = model;
const formError = field("");
</script>

<template>
  <CenteredPage
    v-if="!open"
    title="Invitation needed"
    description="Ask an owner or admin of your organization to invite you."
  >
    <Button :as="Link" href="/login" variant="secondary">Log in</Button>
  </CenteredPage>
  <CenteredPage
    v-else
    title="Create your account"
    :description="offer ? `To join ${offer.organization}` : undefined"
  >
    <form novalidate class="form" @submit="handleSubmit">
      <Message v-if="formError.error" variant="error" appearance="bare">
        {{ formError.error }}
      </Message>
      <Field label="Name" :error="errors.name">
        <Input v-model="name" v-bind="attrs.name" autocomplete="name" />
      </Field>
      <Field label="Email" :error="errors.email">
        <Input
          v-model="email"
          v-bind="attrs.email"
          type="email"
          autocomplete="username"
          :readonly="offer !== null"
        />
      </Field>
      <Field
        label="Password"
        description="At least 10 characters"
        :error="errors.password"
      >
        <PasswordInput
          v-model="password"
          v-bind="attrs.password"
          autocomplete="new-password"
        />
      </Field>
      <Button type="submit" :loading="submitting">Create account</Button>
      <Button
        :as="Link"
        :href="invite ? `/login?invite=${invite}` : '/login'"
        variant="link"
      >
        I already have an account
      </Button>
    </form>
  </CenteredPage>
</template>
