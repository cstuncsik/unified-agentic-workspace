<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { KeyRound } from "@lucide/vue";
import { useConfirm } from "../composables/useConfirm";
import { presets, saveAccount, type Account, type Provider } from "../stores/providers";

const { confirm } = useConfirm();
const { original } = defineProps<{ original?: Account }>();
const emit = defineEmits<{ saved: [account: Account]; cancel: [] }>();
const provider = ref<Provider>(original?.provider ?? "anthropic");
const name = ref(original?.name ?? "");
const endpoint = ref(original?.endpoint ?? presets[provider.value].endpoint);
const models = ref(original?.manualModels.join(", ") ?? "");
const apiKey = ref("");
const clearKey = ref(false);
const submitting = ref(false);
const error = ref("");
const needsKey = computed(() => provider.value === "anthropic" || provider.value === "openAi");
const canSave = computed(
  () =>
    name.value.trim() &&
    endpoint.value.trim() &&
    (!needsKey.value || apiKey.value.trim() || original?.hasKey),
);
const nameField = ref<HTMLInputElement>();
const providerField = ref<HTMLSelectElement>();
const values = computed(() =>
  JSON.stringify([provider.value, name.value, endpoint.value, models.value, clearKey.value]),
);

function clearSecret() {
  apiKey.value = "";
  clearKey.value = false;
}
onUnmounted(clearSecret);

function changeProvider() {
  endpoint.value = presets[provider.value].endpoint;
  models.value = "";
  error.value = "";
  clearSecret();
}

const initial = values.value;
onMounted(() => (original ? nameField : providerField).value?.focus());

async function canLeave() {
  if (submitting.value) return false;
  if (initial !== values.value || apiKey.value) {
    return confirm("Your provider changes haven’t been saved.", "Discard changes?", "Discard");
  }
  return true;
}
defineExpose({ canLeave });

async function save() {
  if (submitting.value || !canSave.value) return;
  const url = endpoint.value.trim();
  const key = apiKey.value.trim();
  const reuse = original?.hasKey && !clearKey.value && !key && url !== original.endpoint;
  if (
    reuse &&
    !(await confirm(
      `The key saved for ${original.endpoint} will be sent to ${url} when you connect. Only proceed if you trust this endpoint.`,
      "Reuse the stored API key?",
      "Reuse key",
    ))
  )
    return;
  submitting.value = true;
  error.value = "";
  try {
    const account = await saveAccount({
      id: original?.id,
      revision: original?.revision,
      provider: provider.value,
      name: name.value.trim(),
      endpoint: url,
      apiKey: key || undefined,
      clearKey: clearKey.value,
      reuseKeyAt: reuse ? url : undefined,
      manualModels: [
        ...new Set(
          models.value
            .split(",")
            .map((s) => s.trim())
            .filter(Boolean),
        ),
      ],
    });

    emit("saved", account);
  } catch (e) {
    error.value = String(e);
  } finally {
    apiKey.value = "";
    submitting.value = false;
  }
}
</script>
<template>
  <form @submit.prevent="save">
    <div class="identity">
      <label>
        Provider
        <select
          ref="providerField"
          v-model="provider"
          class="re-select"
          data-testid="account-provider"
          :disabled="!!original || submitting"
          @change="changeProvider"
        >
          <option v-for="(preset, id) in presets" :key="id" :value="id">{{ preset.name }}</option>
        </select>
      </label>
      <label>
        Account name
        <input
          ref="nameField"
          v-model="name"
          class="re-input"
          data-testid="account-name"
          required
          maxlength="100"
          placeholder="Personal or work"
          :disabled="submitting"
        />
      </label>
    </div>
    <label>
      Base URL
      <input
        v-model="endpoint"
        class="re-input"
        type="url"
        data-testid="account-endpoint"
        required
        placeholder="https://example.com/v1"
        :disabled="submitting"
        spellcheck="false"
        autocapitalize="off"
      />
    </label>
    <p v-if="endpoint.startsWith('http:')">
      HTTP is unencrypted. Local servers may forward requests elsewhere.
    </p>
    <label>
      API key {{ !needsKey ? "(optional)" : "" }}
      <input
        v-model="apiKey"
        class="re-input"
        type="password"
        autocomplete="new-password"
        data-testid="account-key"
        :placeholder="original?.hasKey ? 'Leave blank to keep the stored key' : 'Enter API key'"
        :required="needsKey && !original?.hasKey"
        :disabled="submitting || clearKey"
      />
    </label>
    <label v-if="!needsKey && original?.hasKey" class="clear">
      <input v-model="clearKey" type="checkbox" :disabled="submitting" @change="apiKey = ''" />
      Remove stored key
    </label>
    <p class="secure"><KeyRound :size="14" /> Keys are stored in your OS keychain.</p>
    <label>
      Manual model IDs (optional)
      <input
        v-model="models"
        class="re-input"
        data-testid="account-models"
        :disabled="submitting"
        spellcheck="false"
        placeholder="Separate multiple IDs with commas"
      />
    </label>
    <p>After saving, use “Test &amp; refresh models” to discover available models.</p>
    <p v-if="error" role="alert">{{ error }}</p>
    <div class="actions">
      <button
        class="re-button"
        type="button"
        data-variant="ghost"
        :disabled="submitting"
        @click="emit('cancel')"
      >
        Cancel
      </button>
      <button
        class="re-button"
        type="submit"
        data-variant="brand"
        data-testid="save-account"
        :disabled="submitting || !canSave"
      >
        {{ submitting ? "Saving…" : "Save account" }}
      </button>
    </div>
  </form>
</template>
<style scoped>
.actions,
.secure {
  display: flex;
  align-items: center;
  gap: 8px;
}
p {
  color: var(--re-color-text-muted);
  font-size: 13px;
  overflow-wrap: anywhere;
}
form {
  display: grid;
  gap: 16px;
}
.identity {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 14px;
}
label {
  display: grid;
  gap: 6px;
  font-size: 13px;
  font-weight: 550;
  min-width: 0;
}
.re-select,
.re-input {
  width: 100%;
  min-width: 0;
  background-color: var(--re-color-surface);
  border-radius: 9px;
  font: 400 14px var(--re-font-sans);
}
.clear {
  display: flex;
  align-items: center;
}
label + p,
.clear {
  margin-top: -10px;
  font-size: 12px;
}
.actions {
  justify-content: flex-end;
  padding-top: 16px;
  border-top: 1px solid var(--re-color-border);
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
@container (width < 450px) {
  .identity {
    grid-template-columns: 1fr;
  }
}
</style>
