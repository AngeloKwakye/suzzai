<script setup lang="ts">
import { router } from "@inertiajs/vue3";
import { Button, Message, toast } from "vael-ui";
import { computed, ref } from "vue";
import CenteredPage from "../components/CenteredPage.vue";

const props = defineProps<{
  health: "ok" | "migrations_pending" | "database_unavailable";
  version: string;
}>();

const messages = {
  ok: {
    variant: "success",
    title: "Everything is running",
    text: "The database is connected and up to date.",
  },
  migrations_pending: {
    variant: "warning",
    title: "Database update needed",
    text: "Run “suzzai migrate” to finish setting up.",
  },
  database_unavailable: {
    variant: "error",
    title: "Database unavailable",
    text: "The server can't reach PostgreSQL. Check SUZZAI_DATABASE_URL.",
  },
} as const;

const message = computed(() => messages[props.health]);
const checking = ref(false);

function checkAgain() {
  const unreachable = () => {
    toast("The suzzai server did not respond");
    return false;
  };
  router.reload({
    only: ["health"],
    onStart: () => (checking.value = true),
    onFinish: () => (checking.value = false),
    onNetworkError: unreachable,
    onHttpException: unreachable,
  });
}
</script>

<template>
  <CenteredPage title="Status" :description="`suzzai ${version}`">
    <Message :key="health" :variant="message.variant" :title="message.title">
      {{ message.text }}
    </Message>
    <template #footer>
      <Button variant="secondary" :loading="checking" @click="checkAgain">
        Check again
      </Button>
    </template>
  </CenteredPage>
</template>
