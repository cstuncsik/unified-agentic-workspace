<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { KeyRound, ShieldAlert } from "@lucide/vue";
import { saveIntegration } from "../../api/tools";
import { useConfirm } from "../../composables/useConfirm";
import type { Integration } from "../../types/tools";

const { original } = defineProps<{ original?: Integration }>();
const emit = defineEmits<{ saved: [value: Integration]; cancel: [] }>();
const { confirm } = useConfirm();
const server = original?.server;
const kind = ref(
  original?.kind === "search"
    ? original.hasKey
      ? "brave"
      : "searxng"
    : server && !/^https?:\/\//i.test(server.endpoint)
      ? "stdio"
      : "http",
);
const name = ref(original?.name ?? "");
const endpoint = ref(server?.endpoint ?? "");
const args = ref(server?.args.join("\n") ?? "");
const env = ref(
  Object.entries(server?.env ?? {})
    .map(([name, value]) => name + "=" + value)
    .join("\n"),
);
const initialEnv = env.value;
const secretEnv = ref(server?.secretEnv ?? "");
const trusted = ref(false);
const key = ref("");
const clear = ref(false);
const submitting = ref(false);
const error = ref("");
const local = computed(() => kind.value === "stdio");
const search = computed(() => kind.value === "brave" || kind.value === "searxng");
const form = ref<HTMLFormElement>();
const choices = computed(() =>
  JSON.stringify([
    name.value,
    kind.value,
    endpoint.value,
    args.value,
    env.value,
    secretEnv.value,
    clear.value,
  ]),
);
const initial = choices.value;
const changed = computed(
  () => initial !== choices.value || Boolean(key.value) || (local.value && trusted.value),
);
const serverChanged = computed(
  () =>
    endpoint.value.trim() !== server?.endpoint ||
    (local.value &&
      (args.value !== server?.args.join("\n") ||
        secretEnv.value.trim() !== (server?.secretEnv ?? "") ||
        env.value !== initialEnv)),
);
const reenter = computed(() => original?.hasKey && !clear.value && serverChanged.value);
const needsKey = computed(() => reenter.value || (!original?.hasKey && kind.value === "brave"));
const hasSecret = computed(() => key.value || (original?.hasKey && !clear.value));

onMounted(() => form.value?.querySelector<HTMLElement>(original ? "input" : "select")?.focus());
onUnmounted(() => (key.value = ""));
watch(kind, () => {
  key.value = error.value = "";
  endpoint.value = kind.value === "brave" ? "https://api.search.brave.com/res/v1/web/search" : "";
});
// Never silently carry the launch decision over an edited command.
watch([endpoint, args, env, secretEnv], () => (trusted.value = false));
watch(endpoint, () => (key.value = ""));

async function canLeave() {
  if (submitting.value) return false;
  return (
    !changed.value ||
    confirm("Your connection changes haven’t been saved.", "Discard changes?", "Discard")
  );
}
defineExpose({ canLeave });

function environment() {
  const entries = new Map<string, string>();
  for (const line of env.value.split("\n")) {
    if (!line.trim()) continue;
    const split = line.indexOf("=");
    const id = line.slice(0, split);
    if (
      split < 1 ||
      !/^[A-Za-z_][A-Za-z0-9_]*$/.test(id) ||
      entries.has(id) ||
      (hasSecret.value && id === secretEnv.value.trim())
    )
      throw "Each mapping needs a unique variable name followed by = and its value.";
    entries.set(id, line.slice(split + 1));
  }
  return Object.fromEntries(entries);
}

async function save() {
  if (submitting.value || (local.value && !trusted.value) || (needsKey.value && !key.value.trim()))
    return;
  if (local.value && /^https?:/i.test(endpoint.value.trim())) {
    error.value = "Use the absolute path of an executable for local stdio.";
    return;
  }
  submitting.value = true;
  error.value = "";
  try {
    const integration = await saveIntegration({
      id: original?.id,
      revision: original?.revision,
      name: name.value.trim(),
      kind: search.value ? "search" : "mcp",
      server: {
        endpoint: endpoint.value.trim(),
        args: local.value ? args.value.split("\n").filter(Boolean) : [],
        env: local.value ? environment() : {},
        secretEnv: local.value && hasSecret.value ? secretEnv.value.trim() : null,
      },
      trusted: local.value && trusted.value,
      key: key.value.trim() || undefined,
      clearKey: clear.value,
    });
    emit("saved", integration);
  } catch (e) {
    error.value =
      typeof e === "string" ? e : "Couldn’t save the connection. Check the settings and try again.";
  } finally {
    submitting.value = false;
    key.value = "";
  }
}
</script>
<template>
  <form ref="form" @submit.prevent="save" autocomplete="off">
    <fieldset :disabled="submitting">
      <div class="row">
        <label>
          Connection
          <select
            class="re-select"
            data-testid="integration-kind"
            v-model="kind"
            :disabled="!!original"
          >
            <option value="http">MCP · Streamable HTTP</option>
            <option value="stdio">MCP · Local stdio</option>
            <option value="searxng">Search · SearXNG</option>
            <option value="brave">Search · Brave</option>
          </select>
        </label>
        <label>
          Name
          <input
            v-model="name"
            class="re-input"
            data-testid="integration-name"
            required
            maxlength="100"
            :placeholder="search ? 'Research' : 'Library'"
          />
        </label>
      </div>
      <label>
        {{ local ? "Executable path" : "Endpoint" }}
        <input
          v-model="endpoint"
          class="re-input"
          :type="local ? 'text' : 'url'"
          data-testid="integration-endpoint"
          :placeholder="
            local
              ? '/usr/local/bin/server'
              : search
                ? 'https://example.org/search'
                : 'https://example.org/mcp'
          "
          required
          spellcheck="false"
          autocapitalize="off"
        />
      </label>
      <p v-if="!local">
        {{
          kind === "searxng"
            ? "Use the full /search URL with JSON enabled."
            : "Use HTTPS or a loopback address."
        }}
        {{
          search
            ? "Search queries go to this endpoint, even with a local model."
            : "Leave out credentials and query parameters."
        }}
      </p>
      <template v-else>
        <div class="row">
          <label
            >Arguments
            <textarea
              v-model="args"
              class="re-textarea"
              rows="3"
              data-testid="integration-args"
              placeholder="One argument per line"
              spellcheck="false"
            />
          </label>
          <label
            >Environment
            <textarea
              v-model="env"
              class="re-textarea"
              rows="3"
              data-testid="integration-env"
              placeholder="One NAME=value per line"
              spellcheck="false"
            />
          </label>
        </div>
        <p>
          Arguments and variables are saved as plain text. Put secrets only in the keychain field
          below.
        </p>
      </template>
      <template v-if="kind !== 'searxng'">
        <div :class="{ row: local }">
          <label v-if="local"
            >Secret variable name
            <input
              v-model="secretEnv"
              class="re-input"
              data-testid="integration-secret-env"
              :required="!!hasSecret"
              :disabled="clear"
              placeholder="API_KEY"
              spellcheck="false"
            />
          </label>
          <label>
            {{
              local
                ? "Secret (optional)"
                : search
                  ? "Subscription token"
                  : "Bearer token (optional)"
            }}
            <input
              type="password"
              v-model="key"
              class="re-input"
              data-testid="integration-key"
              autocomplete="new-password"
              :disabled="clear"
              :required="needsKey"
              :placeholder="
                needsKey
                  ? 'Enter token'
                  : original?.hasKey
                    ? 'Leave blank to keep stored key'
                    : 'Enter credential'
              "
            />
          </label>
        </div>
        <p class="secure">
          <KeyRound :size="14" />{{
            reenter
              ? "Re-enter the token for the new destination."
              : "Credentials stay in the OS keychain."
          }}
        </p>
        <label v-if="original?.hasKey && !search" class="choice">
          <input v-model="clear" type="checkbox" @change="key = ''" /> Remove stored credential
        </label>
      </template>
      <div v-if="local" class="warning">
        <p>
          <ShieldAlert :size="16" />Testing or using this server runs it with your user privileges.
          It can read or change files and access the network.
        </p>
        <p v-if="original">
          If the executable changes, verify it again and replace or clear any stored credential
          before trusting it.
        </p>
        <label class="choice"
          ><input type="checkbox" v-model="trusted" data-testid="integration-trust" required /> I
          trust this executable, its arguments and environment.</label
        >
      </div>
      <p v-if="original && !search">
        Saving removes this server’s permissions for every project. Test it again before enabling
        tools.
      </p>
      <p v-if="error" role="alert">{{ error }}</p>
      <div class="actions">
        <button type="button" class="re-button" data-variant="ghost" @click="emit('cancel')">
          Cancel
        </button>
        <button
          type="submit"
          class="re-button"
          data-variant="brand"
          data-testid="save-integration"
          :disabled="
            !changed ||
            !name.trim() ||
            !endpoint.trim() ||
            (local && !trusted) ||
            (needsKey && !key.trim())
          "
        >
          {{ submitting ? "Saving…" : "Save connection" }}
        </button>
      </div>
    </fieldset>
  </form>
</template>
<style scoped>
fieldset,
label {
  display: grid;
  gap: 6px;
  font-size: 13px;
  font-weight: 550;
  min-width: 0;
}
fieldset {
  border: 0;
  padding: 0;
  margin: 0;
  gap: 16px;
}
.row {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px;
}
.re-input,
.re-textarea,
.re-select {
  width: 100%;
  min-width: 0;
  background-color: var(--re-color-surface);
  font: 400 14px/1.45 var(--re-font-sans);
}
.re-textarea {
  resize: vertical;
  padding: 9px 11px;
  max-height: 24vh;
}
p {
  font-size: 12px;
  font-weight: 430;
  color: var(--re-color-text-muted);
}
label + p,
.row + p {
  margin-top: -9px;
}
.actions,
.secure,
.choice,
.warning p {
  display: flex;
  align-items: center;
  gap: 8px;
}
.actions {
  justify-content: flex-end;
  border-top: 1px solid var(--re-color-border);
  padding-top: 16px;
}
.warning {
  padding: 12px;
  background: var(--re-color-bg-muted);
  border-radius: 10px;
}
.warning p {
  align-items: flex-start;
  margin-bottom: 10px;
}
.warning svg {
  color: light-dark(#985404, #ffba6e);
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
@container (width < 480px) {
  .row {
    grid-template-columns: 1fr;
  }
}
</style>
