<script setup lang="ts">
import { nextTick, ref } from "vue";
import { Check, Cloud, Pencil, Plus, RefreshCw, Server, Trash2 } from "@lucide/vue";
import { useConfirm } from "../composables/useConfirm";
import { providerLabel, useProvidersStore, type Account } from "../stores/providers";
import ProviderAccountForm from "./ProviderAccountForm.vue";

const providers = useProvidersStore();
const { confirm } = useConfirm();
const editing = ref(false);
const original = ref<Account>();
const form = ref<InstanceType<typeof ProviderAccountForm>>();
const addButton = ref<HTMLButtonElement>();
const submitting = ref(false);
const results = ref<Record<string, { error?: string; message?: string }>>({});

defineExpose({ canLeave: () => !submitting.value && (form.value?.canLeave() ?? true) });

function edit(account?: Account) {
  original.value = account;
  editing.value = true;
}

async function finish(account?: Account) {
  if (account) {
    providers.update(account);
    results.value[account.id] = {
      message: account.models.length
        ? "Account saved."
        : "Saved. Test the connection to find available models.",
    };
  }
  editing.value = false;
  await nextTick();
  addButton.value?.focus();
}

async function refresh(account: Account) {
  results.value[account.id] = {};
  try {
    const next = await providers.refresh(account);
    results.value[account.id] = {
      message: next.models.length
        ? "Connected. Model list refreshed."
        : "Connected. No models found. Install a model or enter its ID in Edit.",
    };
  } catch (e) {
    results.value[account.id] = {
      error: `${e} If discovery isn’t available, enter a model ID in Edit.`,
    };
  }
}

async function remove(account: Account) {
  if (
    !(await confirm(
      `Remove “${account.name}” and its saved key? Existing chats will keep their messages and attribution.`,
      "Remove account?",
      "Remove",
    ))
  )
    return;
  submitting.value = true;
  try {
    await providers.remove(account);
  } catch (e) {
    results.value[account.id] = { error: String(e) };
    return;
  } finally {
    submitting.value = false;
  }
  await nextTick();
  addButton.value?.focus();
}
</script>

<template>
  <section>
    <div class="heading">
      <h3>{{ editing ? (original ? "Edit account" : "Add account") : "Provider accounts" }}</h3>
      <button
        v-if="!editing"
        ref="addButton"
        class="re-button"
        data-variant="brand"
        data-size="sm"
        data-testid="add-account"
        :disabled="providers.loading || !!providers.error || submitting"
        @click="edit()"
      >
        <Plus :size="16" /> Add account
      </button>
    </div>

    <ProviderAccountForm
      v-if="editing"
      ref="form"
      :original="original"
      @saved="finish"
      @cancel="finish()"
    />
    <p v-else-if="providers.loading" role="status">Loading accounts…</p>
    <p v-else-if="providers.error" role="alert">{{ providers.error }}</p>
    <p v-else-if="!providers.accounts.length">
      Connect Anthropic, OpenAI, Ollama, LM Studio or another OpenAI-compatible server to start
      chatting.
    </p>
    <ul v-else>
      <li v-for="account in providers.accounts" :key="account.id" data-testid="provider-row">
        <div class="row">
          <span class="symbol">
            <Cloud
              v-if="account.provider === 'anthropic' || account.provider === 'openAi'"
              :size="18"
            />
            <Server v-else :size="18" />
          </span>
          <div class="summary">
            <strong>{{ account.name }}</strong>
            <p>
              {{ providerLabel(account.provider) }} · {{ account.models.length }}
              {{ account.models.length === 1 ? "model" : "models" }}
            </p>
          </div>
          <button
            class="re-button icon"
            data-variant="ghost"
            :aria-label="`Edit ${account.name}`"
            title="Edit account"
            data-testid="edit-account"
            :disabled="submitting || providers.refreshing.has(account.id)"
            @click="edit(account)"
          >
            <Pencil :size="16" />
          </button>
          <button
            class="re-button icon"
            data-variant="ghost"
            :aria-label="`Remove ${account.name}`"
            title="Remove account"
            :disabled="submitting || providers.refreshing.has(account.id)"
            @click="remove(account)"
          >
            <Trash2 :size="16" />
          </button>
        </div>
        <div class="row connection">
          <p>{{ account.endpoint }}</p>
          <button
            class="re-button"
            data-size="sm"
            data-variant="outline"
            data-testid="refresh-models"
            :aria-label="`Test connection and refresh models for ${account.name}`"
            :disabled="submitting || providers.refreshing.has(account.id)"
            @click="refresh(account)"
          >
            <RefreshCw :size="14" />
            {{ providers.refreshing.has(account.id) ? "Testing…" : "Test & refresh models" }}
          </button>
        </div>
        <p v-if="results[account.id]?.error" role="alert">{{ results[account.id].error }}</p>
        <p v-else-if="results[account.id]?.message" role="status">
          <Check :size="14" /> {{ results[account.id].message }}
        </p>
      </li>
    </ul>
  </section>
</template>

<style scoped>
.heading,
.row,
[role="status"] {
  display: flex;
  align-items: center;
  gap: 8px;
}
.heading {
  justify-content: space-between;
  margin-bottom: 16px;
}
h3 {
  font-size: 16px;
  font-weight: 600;
  letter-spacing: -0.025em;
}
p {
  color: var(--re-color-text-muted);
  font-size: 13px;
  overflow-wrap: anywhere;
}
ul {
  padding: 0;
  margin: 0;
  display: grid;
  gap: 12px;
  list-style: none;
}
li {
  border: 1px solid var(--re-color-border);
  border-radius: 14px;
  padding: 14px;
  display: grid;
  gap: 12px;
}
.row {
  gap: 6px;
}
.symbol {
  display: grid;
  place-items: center;
  color: var(--accent);
  background: var(--active);
  width: 36px;
  height: 36px;
  border-radius: 10px;
  margin-right: 6px;
  flex: none;
}
.summary {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
}
.summary strong {
  font-weight: 600;
}
.connection {
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 12px;
}
.connection p {
  font-size: 12px;
}
.re-button[data-size="sm"] {
  font-size: 13px;
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
[role="status"] .lucide {
  color: var(--accent);
}

@container (width < 450px) {
  .heading {
    gap: 4px;
    flex-wrap: wrap;
  }
}
</style>
