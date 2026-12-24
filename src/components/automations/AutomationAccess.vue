<script setup lang="ts">
import { computed, ref, shallowRef, watch } from "vue";
import { FileStack, ShieldCheck, Wrench } from "@lucide/vue";
import { list, load } from "../../api/artifacts";
import { listIntegrations } from "../../api/tools";
import { useChatStore } from "../../stores/chat";
import { useLibraryStore } from "../../stores/library";
import type { ArtifactSummary, Revision } from "../../types/artifact";
import type { Plan, Mode } from "../../types/automation";
import type { Integration, RunOptions } from "../../types/tools";
import { modes } from "../../utils/automation";
import { literal } from "../../utils/tools";
import RunLimitFields from "../tools/RunLimitFields.vue";

const plan = defineModel<Plan>({ required: true });
const chat = useChatStore();
const library = useLibraryStore();
const conversations = computed(() => chat.recents.filter((item) => !item.temporary));
const selected = computed(() => conversations.value.find((item) => item.id === plan.value.chatId));
const model = computed(() =>
  chat.models.find(
    ({ account, model }) =>
      account.id === plan.value.accountId &&
      account.revision === plan.value.revision &&
      model === plan.value.model,
  ),
);
const target = computed({
  get: () => plan.value.agent ?? model.value?.key ?? "",
  set(value: string) {
    const choice = chat.models.find((item) => item.key === value);
    const agent = value === "custom";
    Object.assign(plan.value, {
      accountId: choice?.account.id ?? "",
      revision: choice?.account.revision ?? 0,
      agent: agent ? "custom" : null,
      model: choice?.model ?? (agent ? "custom" : ""),
      rules: [],
      sources: [],
    });
    if (agent) {
      plan.value.tools = { ...plan.value.tools, mcp: false, searchId: null, delegate: false };
      delete plan.value.tools.coding;
      plan.value.mode = "readOnly";
    }
  },
});
const connections = shallowRef<Integration[]>([]);
const artifacts = shallowRef<ArtifactSummary[]>([]);
const revisions = shallowRef<Pick<Revision, "id" | "number">[]>([]);
const artifact = ref(plan.value.artifact?.artifactId ?? "");
const issue = ref("");
const revisionIssue = ref("");
const checking = ref(false);
const loading = ref(false);
const search = computed(() => connections.value.filter((i) => i.kind === "search"));
const selectedSearch = computed(() => search.value.find((i) => i.id === plan.value.tools.searchId));
const mcp = computed(() =>
  connections.value
    .filter((i) => i.kind === "mcp")
    .map((i) => ({ ...i, tools: i.tools.filter((t) => t.permission !== "off") }))
    .filter((i) => i.tools.length),
);
const coding = computed({
  get: () => plan.value.tools.coding?.mode ?? "",
  set(value: NonNullable<RunOptions["coding"]>["mode"] | "") {
    const checkout = selected.value?.checkoutId;
    if (checkout && value)
      plan.value.tools.coding = { checkout, mode: value, alternate: null, agent: null };
    else delete plan.value.tools.coding;
  },
});
const descriptions: Record<Mode, string> = {
  readOnly: "Only approved inspections. No edits or commands.",
  ask: "Pause each action for your decision, even after a restart.",
  preapproved: "Allow exact saved rules. Review any exceptions.",
  unrestricted: "Allow enabled tools to act with your OS privileges.",
};

function chooseChat() {
  const value = plan.value;
  value.sources = [];
  value.artifact = null;
  value.rules = [];
  value.append = false;
  artifact.value = "";
  coding.value = "";
  value.tools.mcp = false;
}

watch(
  () => plan.value.chatId,
  async (id, _, onCleanup) => {
    let stale = false;
    onCleanup(() => (stale = true));
    artifacts.value = [];
    connections.value = [];
    issue.value = "";
    checking.value = true;
    const project = selected.value?.projectId ?? null;
    try {
      const [docs, integrations] = await Promise.all([
        id ? list(id) : [],
        listIntegrations(project),
      ]);
      if (stale) return;
      artifacts.value = docs;
      connections.value = integrations;
    } catch {
      if (!stale) issue.value = "Couldn’t list artifacts or tools. Reopen this step to try again.";
    } finally {
      if (!stale) checking.value = false;
    }
  },
  { immediate: true },
);

watch(
  artifact,
  async (id, previous, onCleanup) => {
    let stale = false;
    onCleanup(() => (stale = true));
    const owner = plan.value.chatId;
    revisions.value = [];
    revisionIssue.value = "";
    loading.value = false;
    if (previous !== undefined) selectRevision("");
    if (!owner || !id) return;
    loading.value = true;
    try {
      const doc = await load(owner, id);
      if (stale) return;
      // Keep only immutable revision identifiers. Never use the editor buffer.
      revisions.value = doc.revisions.map(({ id, number }) => ({ id, number }));
      if (!plan.value.artifact) selectRevision(doc.selected);
    } catch {
      if (!stale)
        revisionIssue.value =
          "The selected artifact is unavailable. Choose a different one or remove it.";
    } finally {
      if (!stale) loading.value = false;
    }
  },
  { immediate: true },
);

function selectRevision(id: string) {
  plan.value.artifact =
    artifact.value && id ? { artifactId: artifact.value, revisionId: id } : null;
  plan.value.sources = plan.value.sources.filter((key) => !key.startsWith("artifact/"));
  if (id) plan.value.sources.push("artifact/" + id);
}

const warning = computed(() => {
  const { chatId, tools, agent, mode } = plan.value;
  if (chatId && !selected.value)
    return "Choose an available source chat. Temporary chats can’t be used.";
  if (
    artifact.value &&
    !loading.value &&
    !revisions.value.some((r) => r.id === plan.value.artifact?.revisionId)
  )
    return "Choose a saved revision or remove the artifact.";
  if (agent && !selected.value?.checkoutId)
    return "Select a chat with a checkout and a verified custom agent.";
  if (agent && tools.limits.spendUsd !== null)
    return "Agents can’t enforce a spending cap. Clear the cap or select a supported model.";
  if (tools.coding && tools.coding.checkout !== selected.value?.checkoutId)
    return "The checkout changed. Turn coding tools off and choose the checkout again.";
  if (!checking.value && tools.searchId && !selectedSearch.value)
    return "The search provider is unavailable. Choose another provider or turn off search.";
  if (!checking.value && tools.mcp && !mcp.value.length)
    return "Enable tools in Settings or turn off MCP.";
  if (mode === "readOnly" && tools.coding && tools.coding.mode !== "inspect")
    return "Read-only allows inspection only. Change coding tools to continue.";
  if (mode === "readOnly" && tools.delegate) return "Turn off delegation for read-only runs.";
  if (!model.value && !agent)
    return plan.value.accountId
      ? "This model or account changed. Choose a destination again."
      : "Choose a destination. Manage provider accounts in Settings.";
  return "";
});
const blocked = computed(() => !!warning.value || checking.value || loading.value);
defineExpose({ blocked });
</script>
<template>
  <label
    >Destination
    <select v-model="target" class="re-input" aria-label="Automation destination" required>
      <option value="" disabled>Select a model or agent</option>
      <option v-for="choice in chat.models" :key="choice.key" :value="choice.key">
        {{ choice.model }} · {{ choice.account.name }}
      </option>
      <option value="custom">Verified custom agent · Local, text only</option>
    </select>
  </label>
  <p v-if="model">
    <bdi>{{ literal(model.account.endpoint) }}</bdi> · {{ model.account.name }}
  </p>
  <p v-else-if="plan.agent">
    Verify the executable under Git and agents first. Only one restricted text request is supported.
    Interactive CLIs can’t enforce unattended permissions.
  </p>
  <h3><FileStack :size="17" />Context and results</h3>
  <label
    >Source chat
    <select v-model="plan.chatId" class="re-input" aria-label="Source chat" @change="chooseChat">
      <option :value="null">No chat</option>
      <option v-if="plan.chatId && !selected" :value="plan.chatId" disabled>
        Unavailable chat
      </option>
      <option v-for="item in conversations" :key="item.id" :value="item.id">
        {{ item.preview }}{{ item.projectId ? " · " + library.byId.get(item.projectId)?.name : ""
        }}{{ item.archived ? " · Archived" : "" }}
      </option>
    </select>
  </label>
  <p>Choose individual sources in Review. Earlier messages and drafts stay private.</p>
  <div v-if="artifacts.length || artifact" class="pair">
    <label
      >Artifact
      <select v-model="artifact" class="re-input" aria-label="Automation artifact">
        <option value="">None</option>
        <option v-for="doc in artifacts" :key="doc.id" :value="doc.id">{{ doc.title }}</option>
      </select>
    </label>
    <label v-if="artifact"
      >Version
      <select
        :value="plan.artifact?.revisionId"
        class="re-input"
        aria-label="Pinned version"
        :disabled="loading"
        required
        @change="selectRevision(($event.target as HTMLSelectElement).value)"
      >
        <option v-for="revision in revisions" :key="revision.id" :value="revision.id">
          v{{ revision.number }}
        </option>
      </select>
    </label>
  </div>
  <p v-if="issue || revisionIssue" role="alert">{{ issue || revisionIssue }}</p>
  <label class="line"
    >Save results
    <select v-model="plan.append" class="re-input" aria-label="Save results">
      <option :value="false">New chat for each run</option>
      <option :value="true" :disabled="!selected">Append to source chat</option>
    </select>
  </label>
  <p v-if="plan.append">If the chat is busy, this run waits.</p>
  <template v-if="!plan.agent">
    <h3 id="permission-label"><ShieldCheck :size="17" />Permissions</h3>
    <div class="modes" role="radiogroup" aria-labelledby="permission-label">
      <label
        v-for="(label, key) in modes"
        :key="key"
        :class="{ chosen: plan.mode === key, risk: key === 'unrestricted' }"
      >
        <input
          type="radio"
          name="permission"
          v-model="plan.mode"
          :value="key"
          :aria-label="label"
          @change="plan.rules = []"
        />
        <span
          >{{ label }}<small>{{ descriptions[key] }}</small></span
        >
      </label>
    </div>
    <h3><Wrench :size="17" />Tools</h3>
    <label class="line"
      >Web search
      <select
        class="re-input"
        v-model="plan.tools.searchId"
        aria-label="Automation search"
        :disabled="!plan.tools.searchId && !search.length"
      >
        <option :value="null">Off</option>
        <option v-for="provider in search" :key="provider.id" :value="provider.id">
          {{ provider.name }}
        </option>
      </select>
    </label>
    <p v-if="selectedSearch">
      Queries go to <bdi>{{ literal(selectedSearch.server.endpoint) }}</bdi
      >, including with a local model.
    </p>
    <label class="check">
      <input type="checkbox" v-model="plan.tools.mcp" :disabled="!plan.tools.mcp && !mcp.length" />
      MCP tools
    </label>
    <template v-if="plan.tools.mcp">
      <p v-for="tool in mcp" :key="tool.id">
        <bdi>{{ literal(tool.name) }}</bdi> · {{ literal(tool.server.endpoint) }} ·
        {{ tool.tools.map((t) => literal(t.name)).join(", ") }}
      </p>
    </template>
    <p v-if="!checking && (!mcp.length || !search.length)">
      Configure connections and per-tool permissions in Settings.
    </p>
    <label v-if="selected?.checkoutId || plan.tools.coding" class="line"
      >Coding tools
      <select v-model="coding" class="re-input" aria-label="Automation coding">
        <option value="">Off</option>
        <option value="inspect">Read files and diff</option>
        <option value="edit" :disabled="plan.mode === 'readOnly'">Also patch and commit</option>
        <option value="execute" :disabled="plan.mode === 'readOnly'">
          Also run commands and tests
        </option>
      </select>
    </label>
    <p v-if="coding === 'execute'">
      Commands can change files outside this checkout and access the network.
    </p>
    <label class="check">
      <input
        type="checkbox"
        v-model="plan.tools.delegate"
        :disabled="plan.mode === 'readOnly' && !plan.tools.delegate"
      />
      Allow delegation
    </label>
    <p v-if="plan.tools.delegate">
      Children use the same destination and share the run limits.
      {{
        plan.mode === "unrestricted"
          ? "They may use enabled tools."
          : "Only text tasks are supported."
      }}
    </p>
  </template>
  <h3>Shared limits per run</h3>
  <RunLimitFields v-model="plan.tools.limits" :delegate="plan.tools.delegate" />
  <p v-if="warning" role="alert">{{ warning }}</p>
</template>
<style scoped>
.pair,
.modes {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
  margin-top: 10px;
}
.pair label,
.modes label {
  margin: 0;
}
.modes label {
  display: flex;
  align-items: start;
  gap: 9px;
  border: var(--re-border-default);
  border-radius: 11px;
  padding: 12px;
  cursor: pointer;
}
.modes label:hover {
  background: var(--re-color-bg-subtle);
}
.modes label.chosen {
  background: var(--active);
  border-color: var(--accent);
  color: var(--accent);
}
.modes input {
  margin-top: 3px;
}
.modes small {
  display: block;
  font-size: 13px;
  font-weight: 420;
  color: var(--re-color-text-muted);
  margin-top: 3px;
}
.modes .risk.chosen {
  background: color-mix(in srgb, var(--re-color-danger-text) 9%, transparent);
  border-color: var(--re-color-danger-text);
  color: var(--re-color-danger-text);
}
@media (max-width: 520px) {
  .modes {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
