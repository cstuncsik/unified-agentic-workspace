<script setup lang="ts">
import { computed, nextTick, onMounted, ref, shallowRef } from "vue";
import {
  Check,
  Globe,
  Pencil,
  Plus,
  RefreshCw,
  Server,
  Square,
  Terminal,
  Trash2,
} from "@lucide/vue";
import {
  listIntegrations,
  removeIntegration,
  stopIntegrationTest,
  testIntegration,
} from "../../api/tools";
import { useConfirm } from "../../composables/useConfirm";
import { useChatStore } from "../../stores/chat";
import { useLibraryStore } from "../../stores/library";
import type { Integration } from "../../types/tools";
import IntegrationForm from "./IntegrationForm.vue";
import PermissionRow from "./PermissionRow.vue";

const { confirm } = useConfirm();
const library = useLibraryStore();
const chat = useChatStore();
const scope = ref(library.current?.project?.id ?? "");
const projectId = computed(() => scope.value || null);
const add = ref<HTMLButtonElement>();
const form = ref<InstanceType<typeof IntegrationForm>>();
const editor = shallowRef<Integration | null>();
const integrations = shallowRef<Integration[]>([]);
const busy = ref(false);
const testing = ref("");
const stopping = ref(false);
const message = ref("");
const latest = ref("");
const error = ref("");
const failed = ref(false);
const editingRule = ref("");
const locked = computed(() => busy.value || Boolean(editingRule.value));
const hasMcp = computed(() => integrations.value.some((i) => i.kind === "mcp"));

defineExpose({
  canLeave: () =>
    !busy.value &&
    (editingRule.value
      ? confirm("This tool permission hasn’t been saved.", "Discard changes?", "Discard")
      : (form.value?.canLeave() ?? true)),
});
onMounted(refresh);

async function refresh() {
  busy.value = true;
  failed.value = false;
  error.value = "";
  try {
    integrations.value = await listIntegrations(projectId.value);
  } catch {
    integrations.value = [];
    failed.value = true;
    error.value = "Couldn’t load connections. Check your storage and try again.";
  } finally {
    busy.value = false;
  }
}

async function finish(saved?: Integration) {
  if (saved && editor.value) chat.invalidateTools(saved);
  editor.value = undefined;
  latest.value = saved?.id ?? "";
  message.value =
    saved?.kind === "search"
      ? "Saved. Choose this provider in Tools and limits."
      : "Saved. Test the connection to discover tools.";
  if (saved) await refresh();
  await nextTick();
  add.value?.focus();
}

async function test(integration: Integration) {
  busy.value = true;
  stopping.value = false;
  testing.value = latest.value = integration.id;
  error.value = message.value = "";
  try {
    const next = await testIntegration(integration);
    if (next && next.revision !== integration.revision) chat.invalidateTools(integration);
    message.value =
      integration.kind === "search"
        ? "Search provider connected."
        : "Connected. Review the discovered tools below.";
    await refresh();
  } catch (e) {
    // A failed live check can withdraw the old discovery and its grants.
    await refresh();
    if (failed.value) return;
    if (integrations.value.find((i) => i.id === integration.id)?.revision !== integration.revision)
      chat.invalidateTools(integration);
    error.value =
      typeof e === "string" ? e : "Couldn’t connect. Check the endpoint and credentials.";
  } finally {
    busy.value = false;
    testing.value = "";
  }
}

async function stop(id: string) {
  if (stopping.value || testing.value !== id) return;
  stopping.value = true;
  try {
    await stopIntegrationTest(id);
  } catch {
    if (testing.value === id) {
      stopping.value = false;
      error.value = "Couldn’t confirm that the test stopped. Wait for the connection to close.";
    }
  }
}

async function remove(integration: Integration) {
  if (
    !(await confirm(
      "This removes “" +
        integration.name +
        "”, its credentials and tool permissions. Past messages and tool results stay in your chats.",
      "Remove connection?",
      "Remove",
    ))
  )
    return;
  busy.value = true;
  latest.value = integration.id;
  message.value = "";
  try {
    await removeIntegration(integration);
    chat.invalidateTools(integration);
    await refresh();
    add.value?.focus();
  } catch (e) {
    error.value =
      typeof e === "string" ? e : "Couldn’t remove this connection. Check your storage.";
  } finally {
    busy.value = false;
  }
}

function saved(integration: Integration) {
  chat.invalidateTools(integration, projectId.value);
  editingRule.value = "";
  latest.value = integration.id;
  message.value = "Permission saved.";
  void refresh();
}
</script>
<template>
  <section>
    <div class="heading">
      <h3>
        {{
          editor === undefined
            ? "MCP servers and search"
            : editor
              ? "Edit connection"
              : "Add connection"
        }}
      </h3>
      <button
        v-if="editor === undefined"
        ref="add"
        class="re-button"
        data-variant="brand"
        data-size="sm"
        data-testid="add-integration"
        :disabled="locked || failed"
        @click="editor = null"
      >
        <Plus :size="16" /> Add connection
      </button>
    </div>
    <IntegrationForm
      v-if="editor !== undefined"
      ref="form"
      :original="editor ?? undefined"
      @saved="finish"
      @cancel="finish()"
    />
    <template v-else-if="failed">
      <p role="alert">{{ error }}</p>
      <button class="re-button" data-variant="secondary" @click="refresh">
        Reload connections
      </button>
    </template>
    <template v-else>
      <p v-if="!integrations.length">
        {{
          busy
            ? "Loading connections…"
            : "Connect an MCP server or a web search provider. Choose tools in the composer before sending a message."
        }}
      </p>
      <template v-if="hasMcp">
        <label>
          Tool permissions for
          <select
            v-model="scope"
            class="re-select"
            data-testid="permission-scope"
            :disabled="locked"
            @change="
              latest = '';
              refresh();
            "
          >
            <option value="">Standalone chats</option>
            <option v-for="project in library.projects" :key="project.id" :value="project.id">
              {{ project.name }}
            </option>
          </select>
        </label>
        <p class="hint">
          Enable tools separately for each project. Server descriptions and results may be
          untrusted.
        </p>
      </template>
      <section
        v-for="integration in integrations"
        :key="integration.id"
        data-testid="integration-row"
        :data-name="integration.name"
        class="card"
      >
        <div class="row">
          <span class="symbol">
            <Globe v-if="integration.kind === 'search'" :size="18" />
            <Server v-else-if="/^https?:/i.test(integration.server.endpoint)" :size="18" />
            <Terminal v-else :size="18" />
          </span>
          <div class="identity">
            <strong
              ><bdi>{{ integration.name }}</bdi></strong
            >
            <p v-if="integration.kind === 'search'">
              {{ integration.hasKey ? "Brave" : "SearXNG" }} · Ask before each search
            </p>
            <p v-else>
              MCP ·
              {{ /^https?:/i.test(integration.server.endpoint) ? "Streamable HTTP" : "Local stdio"
              }}<template v-if="integration.protocol"> · {{ integration.protocol }}</template>
            </p>
          </div>
          <button
            class="re-button icon"
            data-variant="ghost"
            :aria-label="'Edit ' + integration.name"
            title="Edit connection"
            :disabled="locked"
            @click="editor = integration"
          >
            <Pencil :size="16" />
          </button>
          <button
            class="re-button icon"
            data-variant="ghost"
            :aria-label="'Remove ' + integration.name"
            title="Remove connection"
            :disabled="locked"
            @click="remove(integration)"
          >
            <Trash2 :size="16" />
          </button>
        </div>
        <div class="connection">
          <p>{{ integration.server.endpoint }}</p>
          <button
            v-if="testing === integration.id"
            class="re-button"
            data-variant="secondary"
            data-size="sm"
            data-testid="stop-integration-test"
            :disabled="stopping"
            @click="stop(integration.id)"
          >
            <Square :size="13" />{{ stopping ? "Stopping…" : "Stop test" }}
          </button>
          <button
            v-else
            class="re-button"
            data-variant="secondary"
            data-size="sm"
            data-testid="test-integration"
            :disabled="locked"
            @click="test(integration)"
          >
            <RefreshCw :size="14" />{{
              integration.kind === "search"
                ? "Test search"
                : /^https?:/i.test(integration.server.endpoint)
                  ? "Test & discover"
                  : "Launch & discover"
            }}
          </button>
        </div>
        <p v-if="integration.kind === 'search'" class="hint">
          Testing sends “UAW connection test” to this provider.
        </p>
        <template v-if="latest === integration.id">
          <p v-if="error" role="alert">{{ error }}</p>
          <p v-else-if="message" role="status"><Check :size="14" />{{ message }}</p>
        </template>
        <template v-if="integration.kind === 'mcp'">
          <p v-if="integration.protocol && !integration.tools.length">No compatible tools found.</p>
          <div v-if="integration.tools.length" class="tools">
            <h4>
              Tools
              <span
                >{{ integration.tools.filter((t) => t.permission !== "off").length }} of
                {{ integration.tools.length }} enabled</span
              >
            </h4>
            <PermissionRow
              v-for="tool in integration.tools"
              :key="
                JSON.stringify([
                  projectId,
                  integration.revision,
                  tool.name,
                  tool.fingerprint,
                  tool.permission,
                  tool.arguments,
                ])
              "
              :tool="tool"
              :integration="integration"
              :project-id="projectId"
              :busy="busy || Boolean(editingRule && editingRule !== integration.id + tool.name)"
              @dirty="editingRule = $event ? integration.id + tool.name : ''"
              @saving="busy = $event"
              @saved="saved(integration)"
            />
          </div>
        </template>
      </section>
    </template>
  </section>
</template>
<style scoped>
section {
  font-size: 13px;
  overflow-wrap: anywhere;
}
.heading,
.row,
.connection,
label,
h4,
[role="status"] {
  display: flex;
  align-items: center;
  gap: 8px;
}
.heading,
.connection,
label,
h4 {
  justify-content: space-between;
  flex-wrap: wrap;
}
.heading {
  margin-bottom: 16px;
}
h3 {
  font-size: 16px;
  font-weight: 600;
  letter-spacing: -0.025em;
}
label,
h4,
strong {
  font-weight: 600;
}
.re-select {
  max-width: 100%;
  background-color: var(--re-color-surface);
  height: 34px;
  font-size: 13px;
}
p,
h4 span {
  color: var(--re-color-text-muted);
  font-weight: 430;
}
.hint {
  margin-block: 8px 16px;
}
.card {
  padding: 14px;
  border: 1px solid var(--re-color-border);
  border-radius: 14px;
}
.card + .card {
  margin-top: 12px;
}
.identity {
  flex: 1;
  min-width: 0;
}
strong {
  font-size: 14px;
}
.symbol {
  background: var(--active);
  color: var(--accent);
  width: 36px;
  height: 36px;
  display: grid;
  place-items: center;
  border-radius: 10px;
  margin-right: 4px;
  flex: none;
}
.connection,
[role="status"],
[role="alert"] {
  margin-top: 12px;
}
.connection p,
h4 span {
  font-size: 12px;
}
[role="status"] svg {
  color: var(--accent);
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
h4 {
  margin-block: 16px 8px;
  font-size: 13px;
}
.tools {
  margin-bottom: -9px;
}
.re-button[data-size="sm"] {
  font-size: 13px;
}
</style>
