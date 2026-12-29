<script setup lang="ts">
import { Link, router } from "@inertiajs/vue3";
import { Button, Message } from "vael-ui";
import { ref } from "vue";
import CenteredPage from "../components/CenteredPage.vue";
import { roleLabel } from "../format";
import type { Offer } from "../types";

const props = defineProps<{
  offer: Offer | null;
  invite: string;
  signedInAs: string | null;
  errors: { form?: string };
}>();

const accepting = ref(false);

function accept() {
  router.post(
    `/invitations/${props.invite}`,
    {},
    {
      onStart: () => (accepting.value = true),
      onFinish: () => (accepting.value = false),
    },
  );
}
</script>

<template>
  <CenteredPage
    v-if="!offer"
    title="This invitation doesn't work"
    description="It has expired or was already used. Ask for a new one."
  >
    <Button :as="Link" href="/" variant="secondary">Go to start</Button>
  </CenteredPage>
  <CenteredPage
    v-else
    :title="`Join ${offer.organization}`"
    :description="`You're invited as ${roleLabel(offer.role)?.toLowerCase()}, using ${offer.email}.`"
  >
    <div class="form">
      <Message v-if="errors.form" variant="error" appearance="bare">
        {{ errors.form }}
      </Message>
      <template v-if="signedInAs === offer.email">
        <Button :loading="accepting" @click="accept">Join</Button>
      </template>
      <template v-else-if="signedInAs">
        <p class="muted">
          You're logged in as {{ signedInAs }}. Log out, then open this link
          again.
        </p>
        <Button variant="secondary" @click="router.post('/logout')">
          Log out
        </Button>
      </template>
      <template v-else>
        <Button :as="Link" :href="`/register?invite=${invite}`">
          Create an account
        </Button>
        <Button
          :as="Link"
          :href="`/login?invite=${invite}`"
          variant="secondary"
        >
          Log in
        </Button>
      </template>
    </div>
  </CenteredPage>
</template>
