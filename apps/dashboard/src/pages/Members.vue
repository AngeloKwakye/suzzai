<script setup lang="ts">
import { router } from "@inertiajs/vue3";
import {
  Button,
  Card,
  Field,
  Input,
  Message,
  Select,
  Tag,
  confirmAction,
} from "vael-ui";
import { computed, ref } from "vue";
import AppShell from "../components/AppShell.vue";
import FormDialog from "../components/FormDialog.vue";
import SecretDialog from "../components/SecretDialog.vue";
import { canManage, formatDate, roleItems, roleLabel } from "../format";
import type { Invitation, Member, Organization, Role, User } from "../types";
import { useServerForm } from "../useServerForm";

const props = defineProps<{
  user: User;
  organization: Organization;
  members: Member[];
  invitations: Invitation[];
  errors: { form?: string };
}>();

const base = computed(() => `/orgs/${props.organization.slug}`);
const manages = computed(() => canManage(props.organization.role));

/** Only owners can grant or change the owner role. */
const canAssign = (role: Role) =>
  manages.value && (role !== "owner" || props.organization.role === "owner");
const assignable = computed(() =>
  roleItems.filter((item) => canAssign(item.value)),
);

const inviting = ref(false);
const invitationLink = ref<string>();
const inviteForm = useServerForm(
  () => `${base.value}/invitations`,
  { email: "", role: "member" as Role },
  (page) => {
    inviting.value = false;
    const { invitationPath } = page.flash as { invitationPath?: string };
    if (invitationPath) {
      invitationLink.value = window.location.origin + invitationPath;
    }
  },
);
const { email, role: inviteRole } = inviteForm.model;

function invite() {
  inviteForm.reset();
  inviting.value = true;
}

function setRole(member: Member, role: Role | null | undefined) {
  if (!role || role === member.role) return;
  router.post(
    `${base.value}/members/${member.id}`,
    { role },
    { preserveScroll: true },
  );
}

async function remove(member: Member) {
  const leaving = member.id === props.user.id;
  const { result } = confirmAction({
    title: leaving
      ? `Leave ${props.organization.name}?`
      : `Remove ${member.name}?`,
    description: leaving
      ? "You'll need a new invitation to come back."
      : `They lose access to ${props.organization.name} immediately.`,
    confirmLabel: leaving ? "Leave" : "Remove",
    variant: "danger",
  });
  if (await result) {
    router.delete(`${base.value}/members/${member.id}`, {
      preserveScroll: true,
    });
  }
}

function revoke(invitation: Invitation) {
  router.delete(`${base.value}/invitations/${invitation.id}`, {
    preserveScroll: true,
  });
}
</script>

<template>
  <AppShell title="Members" :description="organization.name">
    <template v-if="manages" #actions>
      <Button @click="invite">Invite someone</Button>
    </template>

    <Message v-if="errors.form" variant="error">{{ errors.form }}</Message>

    <Card>
      <ul class="rows">
        <li v-for="member in members" :key="member.id">
          <div>
            {{ member.name }}
            <p class="muted">{{ member.email }}</p>
          </div>
          <Select
            v-if="canAssign(member.role)"
            :model-value="member.role"
            :items="assignable"
            :aria-label="`Role of ${member.name}`"
            size="sm"
            :ui="{ trigger: { style: { inlineSize: '8rem' } } }"
            @update:model-value="setRole(member, $event)"
          />
          <Tag v-else>{{ roleLabel(member.role) }}</Tag>
          <Button
            v-if="member.id === user.id || canAssign(member.role)"
            variant="outline"
            size="sm"
            :aria-label="
              member.id === user.id
                ? 'Leave this organization'
                : `Remove ${member.name}`
            "
            :ui="{ root: { style: { minInlineSize: '5.5rem' } } }"
            @click="remove(member)"
          >
            {{ member.id === user.id ? "Leave" : "Remove" }}
          </Button>
        </li>
      </ul>
    </Card>

    <Card v-if="invitations.length" title="Waiting to join">
      <ul class="rows">
        <li v-for="invitation in invitations" :key="invitation.id">
          <div>
            {{ invitation.email }}
            <p class="muted">Expires {{ formatDate(invitation.expires_at) }}</p>
          </div>
          <Tag>{{ roleLabel(invitation.role) }}</Tag>
          <Button
            v-if="canAssign(invitation.role)"
            variant="outline"
            size="sm"
            :aria-label="`Cancel invitation for ${invitation.email}`"
            @click="revoke(invitation)"
          >
            Cancel
          </Button>
        </li>
      </ul>
    </Card>

    <FormDialog
      v-model:open="inviting"
      title="Invite someone"
      description="You'll get a link to send them. suzzai doesn't send it for you."
      submit-label="Create link"
      :submitting="inviteForm.submitting.value"
      @submit="inviteForm.handleSubmit"
    >
      <Field label="Email" :error="inviteForm.errors.email">
        <Input
          v-model="email"
          v-bind="inviteForm.attrs.email"
          type="email"
          autocomplete="off"
        />
      </Field>
      <Field label="Role" :error="inviteForm.errors.role">
        <Select
          v-model="inviteRole"
          v-bind="inviteForm.attrs.role"
          :items="assignable"
        />
      </Field>
    </FormDialog>

    <SecretDialog
      v-model="invitationLink"
      title="Send this link"
      description="It works once, for 7 days, and only for the address you entered. You can't see it again."
      label="Invitation link"
    />
  </AppShell>
</template>
