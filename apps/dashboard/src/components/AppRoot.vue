<script setup lang="ts">
import { ConfigProvider, DialogHost, Toaster } from "vael-ui";
</script>

<template>
  <ConfigProvider>
    <slot />
    <footer>
      <a href="https://github.com/AngeloKwakye/suzzai">Source code</a>
    </footer>
    <DialogHost />
    <Toaster />
  </ConfigProvider>
</template>

<style scoped>
footer {
  padding: 1rem;
  font-size: 0.875rem;
  text-align: center;
}

a {
  color: var(--ui-text-muted);
}
</style>
