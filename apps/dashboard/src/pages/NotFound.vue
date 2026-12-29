<script setup lang="ts">
import { Head, Link } from "@inertiajs/vue3";
import { Button, Card } from "vael-ui";
</script>

<template>
  <Head title="Page not found" />
  <Card title="Page not found" description="Check the address and try again.">
    <Button :as="Link" href="/" variant="secondary">Go to status</Button>
  </Card>
</template>
