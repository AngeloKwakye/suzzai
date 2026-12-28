<script setup lang="ts">
import { Button, Dialog, Message } from "vael-ui";

defineProps<{
  title: string;
  description?: string;
  submitLabel: string;
  submitting: boolean;
  error?: string;
}>();
defineEmits<{ submit: [event: Event] }>();

const open = defineModel<boolean>("open", { required: true });
</script>

<template>
  <Dialog v-model:open="open" :title="title" :description="description">
    <form novalidate class="form" @submit="$emit('submit', $event)">
      <Message v-if="error" variant="error" appearance="bare">
        {{ error }}
      </Message>
      <slot />
      <Button type="submit" :loading="submitting">{{ submitLabel }}</Button>
    </form>
  </Dialog>
</template>
