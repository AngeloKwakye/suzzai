<script setup lang="ts">
import { Head } from "@inertiajs/vue3";
import { Card } from "vael-ui";

defineProps<{ title: string; description?: string }>();
</script>

<template>
  <Head :title="title" />
  <main>
    <Card :title="title" :description="description">
      <slot />
      <template v-if="$slots.footer" #footer><slot name="footer" /></template>
    </Card>
  </main>
</template>

<style scoped>
main {
  max-width: 28rem;
  margin: 0 auto;
  padding: 12vh 1rem 2rem;
}
</style>
