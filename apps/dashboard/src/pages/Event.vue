<script setup lang="ts">
import { Link } from "@inertiajs/vue3";
import { Button } from "vael-ui";
import AppShell from "../components/AppShell.vue";
import EventCards from "../components/EventCards.vue";
import type { Application, EventDetail, Organization } from "../types";

defineProps<{
  organization: Organization;
  application: Application;
  event: EventDetail;
}>();
</script>

<template>
  <AppShell :title="event.title" :description="application.name">
    <template #actions>
      <Button
        :as="Link"
        :href="`/orgs/${organization.slug}/applications/${application.id}/events`"
        variant="secondary"
      >
        All events
      </Button>
    </template>
    <EventCards title="Details" :event="event" />
  </AppShell>
</template>
