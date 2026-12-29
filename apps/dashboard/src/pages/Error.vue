<script setup lang="ts">
import { Link } from "@inertiajs/vue3";
import { Button } from "vael-ui";
import { computed } from "vue";
import CenteredPage from "../components/CenteredPage.vue";

const props = defineProps<{ status: number }>();

const messages: Record<number, [title: string, description: string]> = {
  403: ["Not allowed", "You don't have permission to do this."],
  404: [
    "Page not found",
    "It may have been removed, or you may not have access to it.",
  ],
  503: [
    "Temporarily unavailable",
    "The server can't reach its database. Try again in a moment.",
  ],
};

const message = computed(
  () =>
    messages[props.status] ??
    (props.status < 500
      ? ["That didn't work", "Go back, reload the page and try again."]
      : ["Something went wrong", "The problem is on our side. Try again."]),
);
</script>

<template>
  <CenteredPage :title="message[0] ?? ''" :description="message[1]">
    <Button
      :as="Link"
      :href="status === 503 ? '/status' : '/'"
      variant="secondary"
    >
      {{ status === 503 ? "Check status" : "Go to start" }}
    </Button>
  </CenteredPage>
</template>
