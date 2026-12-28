<script setup lang="ts">
import { Button, Dialog, Field, Input, toast } from "vael-ui";
import { computed } from "vue";

defineProps<{ title: string; description: string; label: string }>();

/** Shown while set. Closing the dialog forgets it. */
const secret = defineModel<string>();

const open = computed({
  get: () => secret.value !== undefined,
  set: (value) => {
    if (!value) secret.value = undefined;
  },
});

async function copy() {
  try {
    await navigator.clipboard.writeText(secret.value ?? "");
    toast("Copied");
  } catch {
    // Browsers only allow this over HTTPS or on localhost.
    toast("Your browser blocked copying. Select the text and copy it.");
  }
}
</script>

<template>
  <Dialog
    v-model:open="open"
    :title="title"
    :description="description"
    :close-on-overlay="false"
  >
    <Field :label="label">
      <Input :model-value="secret ?? ''" readonly />
    </Field>
    <template #footer>
      <Button variant="secondary" @click="open = false">Done</Button>
      <Button @click="copy">Copy</Button>
    </template>
  </Dialog>
</template>
