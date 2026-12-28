<script setup lang="ts">
import { ConfigProvider, Toaster } from "vael-ui";
</script>

<template>
  <ConfigProvider>
    <main class="page">
      <slot />
    </main>
    <Toaster />
  </ConfigProvider>
</template>

<style scoped>
.page {
  max-width: 36rem;
  margin: 0 auto;
  padding: 15vh 1.5rem 2rem;
}
</style>
