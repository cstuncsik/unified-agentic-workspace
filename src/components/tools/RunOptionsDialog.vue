<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from "vue";
import { Globe, Network, Server, Settings2, Wrench, X } from "@lucide/vue";
import { listIntegrations } from "../../api/tools";
import { useChatStore } from "../../stores/chat";
import { useLibraryStore } from "../../stores/library";
import type { Integration, Limits, RunOptions } from "../../types/tools";

const emit = defineEmits<{ close: []; settings: [] }>();
const chat = useChatStore();
const library = useLibraryStore();
const scope = chat.summary?.projectId ?? null;
const projectName = scope ? library.byId.get(scope)?.name : null;
const previous = chat.toolChoice?.options;
const options = ref<RunOptions>({
  searchId: previous?.searchId ?? null,
  mcp: previous?.mcp ?? false,
  delegate: previous?.delegate ?? false,
  limits: previous
    ? { ...previous.limits }
    : { seconds: 300, requests: 12, concurrency: 3, depth: 2, children: 6, spendUsd: null },
});
const fields = [
  ["seconds", "Time (seconds)", 5, 3600],
  ["requests", "Model requests", 1, 64],
  ["concurrency", "Concurrent tasks", 1, 8],
  ["children", "Child runs", 0, 24],
  ["depth", "Nesting levels", 0, 5],
] as const;
const cap = ref<number | "">(options.value.limits.spendUsd ?? "");
const dialog = ref<HTMLDialogElement>();
const connections = shallowRef<Integration[]>([]);
const loading = ref(true);
const error = ref("");
const search = computed(() => connections.value.filter((i) => i.kind === "search"));
const selected = computed(() => search.value.find((i) => i.id === options.value.searchId));
const servers = computed(() =>
  connections.value
    .filter((i) => i.kind === "mcp")
    .map((i) => ({ ...i, tools: i.tools.filter((t) => t.permission !== "off") }))
    .filter((i) => i.tools.length),
);
const blocked = computed(
  () =>
    loading.value ||
    (options.value.searchId && !selected.value) ||
    (options.value.mcp && !servers.value.length) ||
    (options.value.delegate && (!options.value.limits.children || !options.value.limits.depth)),
);
onMounted(async () => {
  dialog.value?.showModal();
  try {
    connections.value = await listIntegrations(scope);
  } catch {
    error.value = "Couldn’t load connections. Reopen this dialog to retry.";
  } finally {
    loading.value = false;
  }
});

function apply() {
  if (blocked.value || chat.busy) return;
  const limits: Limits = { ...options.value.limits, spendUsd: cap.value === "" ? null : cap.value };
  const provider = selected.value;
  chat.toolChoice = {
    projectId: scope,
    options: { ...options.value, limits },
    search: provider ? provider.name + " · " + provider.server.endpoint : null,
  };
  emit("close");
}
</script>
<template>
  <dialog
    ref="dialog"
    class="re-dialog library-dialog"
    data-testid="run-tools"
    aria-labelledby="options-title"
    @cancel.prevent="emit('close')"
  >
    <header class="re-dialog__header">
      <h2 id="options-title"><Wrench :size="19" />Tools and limits</h2>
      <button
        class="re-button icon"
        data-variant="ghost"
        aria-label="Close tools and limits"
        @click="emit('close')"
      >
        <X :size="18" />
      </button>
    </header>
    <form class="re-dialog__body" id="tools-options" @submit.prevent="apply">
      <div class="row">
        <h3>
          Next message <span>· {{ projectName ?? "Standalone chat" }}</span>
        </h3>
        <button
          class="re-button"
          data-variant="ghost"
          type="button"
          data-size="sm"
          @click="emit('settings')"
        >
          <Settings2 :size="15" /> Connections
        </button>
      </div>
      <p v-if="error" role="alert">{{ error }}</p>
      <p v-else-if="loading" role="status">Loading connections…</p>
      <label class="row">
        <span><Globe :size="16" />Web search</span>
        <select
          class="re-input"
          data-testid="search-provider"
          v-model="options.searchId"
          :disabled="loading || (!search.length && !options.searchId)"
        >
          <option :value="null">Off</option>
          <option v-for="i in search" :key="i.id" :value="i.id">{{ i.name }}</option>
          <option v-if="!selected && options.searchId" :value="options.searchId" disabled>
            Unavailable
          </option>
        </select>
      </label>
      <p v-if="selected">
        Review each query before sending it to <bdi>{{ selected.server.endpoint }}</bdi
        >, even with a local model.
      </p>
      <p v-else-if="options.searchId" role="alert">
        Choose an available provider or turn search off.
      </p>
      <p v-else-if="!loading && !search.length">
        Add a search provider in Connections. History and file search stay on this device.
      </p>
      <label class="row toggle">
        <span><Server :size="16" />MCP tools</span>
        <input
          v-model="options.mcp"
          type="checkbox"
          data-testid="use-mcp"
          :disabled="loading || (!servers.length && !options.mcp)"
        />
      </label>
      <p v-if="!servers.length" :role="options.mcp ? 'alert' : undefined">
        Enable tools in Connections for {{ projectName ?? "standalone chats" }}.
      </p>
      <div v-for="i in servers" :key="i.id" class="server">
        <p>
          <bdi>{{ i.name }}</bdi> · {{ i.server.endpoint }}
        </p>
        <p>{{ i.tools.map((t) => t.name).join(", ") }}</p>
      </div>
      <label class="row toggle">
        <span><Network :size="16" />Allow delegation</span>
        <input type="checkbox" data-testid="use-delegation" v-model="options.delegate" />
      </label>
      <p>Review each child’s goal, context, tools and destination before it starts.</p>
      <section>
        <h3>Shared limits</h3>
        <p>Limits apply to this run and all its children. They reset after sending.</p>
        <div class="limits">
          <label v-for="[key, label, min, max] in fields" :key="key"
            >{{ label }}
            <input
              class="re-input"
              v-model.number="options.limits[key]"
              :data-testid="'limit-' + key"
              type="number"
              :min="min"
              :max="max"
              required
            />
          </label>
          <label
            >Hard cap (USD)
            <input
              class="re-input"
              data-testid="limit-spendUsd"
              type="number"
              v-model.number="cap"
              min="0.000001"
              max="100000"
              step="any"
              placeholder="None"
            />
          </label>
        </div>
        <p
          v-if="options.delegate && (!options.limits.children || !options.limits.depth)"
          role="alert"
        >
          Delegation requires at least one child and one nesting level.
        </p>
        <p v-if="cap !== ''">
          Hard caps require gpt-4o-mini at the standard OpenAI endpoint with search and MCP off.
          Each request reserves the maximum cost. To use time and request limits alone, clear this
          field.
        </p>
      </section>
    </form>
    <footer class="re-dialog__footer">
      <button class="re-button" data-variant="ghost" @click="emit('close')">Cancel</button>
      <button
        class="re-button"
        data-variant="brand"
        type="submit"
        form="tools-options"
        data-testid="apply-tools"
        :disabled="!!blocked || chat.busy"
      >
        Apply to next message
      </button>
    </footer>
  </dialog>
</template>
<style scoped>
.row,
label.row span {
  display: flex;
  align-items: center;
  gap: 8px;
}
.row {
  justify-content: space-between;
  flex-wrap: wrap;
}
.row button {
  color: var(--accent);
  font-size: 13px;
}
.row span svg {
  color: var(--re-color-text-muted);
}
.row select {
  max-width: 56%;
  margin: 0;
  height: 38px;
  padding-block: 6px;
}
label.row {
  margin-top: 12px;
  cursor: pointer;
  min-height: 24px;
}
.row + p,
.server {
  margin-top: 4px;
}
h3 span {
  font-weight: 430;
  color: var(--re-color-text-muted);
}
input[type="checkbox"] {
  width: 17px;
  height: 17px;
  accent-color: var(--re-color-accent-600);
  cursor: pointer;
}
section {
  border-top: 1px solid var(--re-color-border);
  margin-top: 18px;
  padding-top: 16px;
}
section p {
  margin-top: 5px;
}
.limits {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  margin-block: 12px;
  gap: 10px 14px;
}
.limits label {
  font-size: 13px;
  margin: 0;
  min-width: 0;
}
.limits input {
  min-width: 0;
}
.server {
  border-left: 2px solid var(--re-color-border-strong);
  padding-left: 9px;
}
.server p {
  font-size: 12px;
}
.server bdi {
  color: var(--re-color-text);
  font-weight: 550;
}
@media (max-width: 510px) {
  .limits {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .row select {
    max-width: 100%;
  }
}
</style>
