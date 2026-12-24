<script setup lang="ts">
import { computed, ref, shallowRef, watch } from "vue";
import {
  Check,
  FileDiff,
  FolderGit2,
  GitBranch,
  GitFork,
  RefreshCw,
  Trash2,
  Unlink,
} from "@lucide/vue";
import {
  workspace,
  changeCheckout,
  type Change,
  type Checkout,
  type Entry,
  type Scope,
  type Workspace,
} from "../api/checkouts";
import { useCheckouts } from "../stores/checkouts";
import { useChatStore } from "../stores/chat";
import { useConfirm } from "../composables/useConfirm";
import PullRequestLink from "./github/PullRequestLink.vue";

const props = defineProps<{ chatId?: string; projectId?: string }>();
const scope = computed<Scope | undefined>(() =>
  props.chatId
    ? { chat: props.chatId }
    : props.projectId
      ? { project: props.projectId }
      : undefined,
);
const store = useCheckouts();
const chat = useChatStore();
const { confirm } = useConfirm();
const state = shallowRef<Workspace>();
const entry = computed(() =>
  state.value?.entries.find((e) => e.checkout.id === state.value?.selected),
);
const active = computed(() => entry.value?.checkout);
const others = computed(
  () => state.value?.entries.filter((e) => e.checkout.id !== active.value?.id) ?? [],
);
const manageable = computed(
  () =>
    state.value?.entries.filter((e) => e.checkout.kind === "managed" || e.ownership.recovery) ?? [],
);
const inspection = computed(() => state.value?.inspection);
const branches = computed(() => inspection.value?.branches ?? []);
const error = ref("");
const busy = ref(false);
const path = ref("");
const branch = ref("");
const base = ref("");
const choice = ref("");
const selectedBase = computed(() => branches.value.find((b) => b.name === base.value));
const needsBranch = computed(() =>
  state.value?.entries.some(
    (e) =>
      !e.missing &&
      e.checkout.repository === active.value?.repository &&
      e.checkout.branch === base.value,
  ),
);
const kind = { primary: "Primary", user: "User worktree", managed: "UAW worktree" };
const branchName = (c: Checkout) => c.branch ?? "Detached HEAD";
const folder = (c: Checkout) => c.path.split(/[\\/]/).pop();
const lineClass = (line: string) => {
  if (line === "Staged" || line === "Unstaged") return "heading";
  if (line.startsWith("+")) return "added";
  if (line.startsWith("-")) return "removed";
  if (line.startsWith("@@")) return "chunk";
  return "";
};
const changes = computed(() => inspection.value?.status.split("\n").filter(Boolean) ?? []);
const patch = computed(() => inspection.value?.patch);
const lines = computed(() => patch.value?.split("\n") ?? []);
const message = (e: unknown) =>
  typeof e === "string" ? e : "Couldn’t load this checkout. Refresh and try again.";

let revision = 0;
watch(
  scope,
  () => {
    state.value = undefined;
    path.value = branch.value = base.value = choice.value = "";
    void load();
  },
  { immediate: true },
);

async function load(diff = false, change?: Change) {
  const owner = scope.value;
  const ticket = ++revision;
  if (!owner) return;
  error.value = "";
  busy.value = true;
  try {
    if (change) {
      await changeCheckout(owner, state.value?.selected ?? null, change);
      if ("chat" in owner) await chat.refresh();
      if (ticket !== revision) return;
      path.value = branch.value = base.value = choice.value = "";
    }
    const next = await workspace(owner, true, diff);
    if (ticket !== revision) return;
    state.value = next;
    if (!selectedBase.value) {
      base.value =
        branches.value.find((b) => b.name === active.value?.branch)?.name ??
        branches.value[0]?.name ??
        "";
    }
    if (!others.value.some((e) => e.checkout.id === choice.value))
      choice.value = others.value.find((e) => !e.missing)?.checkout.id ?? "";
  } catch (e) {
    if (ticket === revision) error.value = message(e);
  } finally {
    if (ticket === revision) {
      busy.value = false;
      if (props.chatId === store.chatId) void store.refresh();
    }
  }
}

function create() {
  const selected = selectedBase.value;
  if (selected)
    void load(false, {
      type: "create",
      base: selected,
      name: branch.value.trim() || selected.name,
    });
}

async function remove(c: Checkout) {
  if (!c.branch) return;
  const owner = scope.value;
  if (
    (await confirm(
      `Remove the clean worktree at ${c.path}? The branch ${branchName(c)} stays in Git. This deletes the directory from disk.`,
      "Remove worktree?",
      "Remove worktree",
    )) &&
    scope.value === owner
  ) {
    await load(false, { type: "remove", id: c.id, path: c.path, branch: c.branch });
  }
}

async function recover(e: Entry) {
  const owner = scope.value;
  const token = e.ownership.recovery;
  if (
    token &&
    (await confirm(
      `A previous job may still be writing to ${e.checkout.path}. Inspect the checkout and stop any surviving processes first. Only continue if you have verified that all writers stopped.`,
      "Recover writer access?",
      "I verified all writers stopped",
    )) &&
    scope.value === owner
  ) {
    await load(false, { type: "recover", id: e.checkout.id, token });
  }
}
</script>

<template>
  <section class="checkouts" aria-label="Repository and worktrees" :aria-busy="busy">
    <header>
      <FolderGit2 :size="16" />
      <h3>{{ projectId ? "Project checkout" : "Repository" }}</h3>
      <button
        class="re-button icon"
        data-variant="ghost"
        data-testid="checkout-refresh"
        :disabled="busy"
        aria-label="Refresh local Git status"
        title="Refresh local Git status"
        @click="load(patch != null)"
      >
        <RefreshCw :size="14" />
      </button>
    </header>
    <p v-if="projectId">New chats start here. Existing chats keep their current checkout.</p>
    <p v-if="error || state?.warning" role="alert">{{ error || state?.warning }}</p>
    <p v-if="!scope">Start a regular chat to attach a checkout.</p>
    <p v-else-if="!state && busy" role="status">Loading checkouts…</p>
    <template v-else-if="state">
      <div v-if="active" class="current" data-testid="checkout-active">
        <div class="row">
          <GitBranch :size="15" />
          <strong>{{ branchName(active) }}</strong>
          <button
            class="re-button icon"
            data-variant="ghost"
            aria-label="Detach checkout"
            title="Detach checkout and keep files"
            data-testid="checkout-detach"
            :disabled="busy"
            @click="load(false, { type: 'detach' })"
          >
            <Unlink :size="14" />
          </button>
        </div>
        <p>
          {{ kind[active.kind] }}<template v-if="entry?.ownership.busy"> · Writer active</template>
        </p>
        <bdi class="path">{{ active.path }}</bdi>
        <p v-if="entry?.ownership.recovery" role="alert">
          Writer interrupted. Check recovery below before editing.
        </p>
      </div>
      <form
        v-else
        class="group"
        @submit.prevent="load(false, { type: 'attach', path: path.trim() })"
      >
        <label>
          Repository path
          <input
            v-model="path"
            data-testid="checkout-path"
            aria-label="Repository path"
            class="re-input"
            placeholder="Absolute path to a local checkout"
            spellcheck="false"
            autocomplete="off"
            required
          />
        </label>
        <p>Use an existing checkout or create an isolated worktree after attaching.</p>
        <button
          class="re-button"
          data-variant="brand"
          data-size="sm"
          data-testid="checkout-attach"
          :disabled="busy || !path.trim()"
        >
          Attach repository
        </button>
      </form>

      <PullRequestLink v-if="chatId && active" :chat-id="chatId" :checkout-id="active.id" />

      <div v-if="inspection" class="group section">
        <div class="row" data-testid="checkout-status">
          <Check v-if="!changes.length" :size="15" />
          <FileDiff v-else :size="15" />
          <strong>{{
            changes.length
              ? `${changes.length} local change${changes.length === 1 ? "" : "s"}`
              : "Clean checkout"
          }}</strong>
          <button
            v-if="changes.length || patch != null"
            class="re-button"
            data-variant="secondary"
            data-size="sm"
            data-testid="checkout-diff"
            :aria-expanded="patch != null"
            :disabled="busy"
            @click="load(patch == null)"
          >
            {{ patch == null ? "Show diff" : "Hide diff" }}
          </button>
        </div>
        <pre v-if="changes.length" class="changes" tabindex="0" aria-label="Local status">{{
          inspection.status.trimEnd()
        }}</pre>
        <template v-if="patch != null">
          <p>Tracked changes</p>
          <pre
            v-if="patch"
            class="patch"
            data-testid="checkout-patch"
            aria-label="Git diff"
            tabindex="0"
          ><span v-for="(line, i) in lines" :key="i" :class="lineClass(line)">{{ line }}{{ "\n" }}</span></pre>
          <p v-else>No tracked changes to display.</p>
        </template>
      </div>

      <form
        v-if="others.length"
        class="section group"
        @submit.prevent="load(false, { type: 'choose', id: choice })"
      >
        <label>
          Use an existing checkout
          <select
            v-model="choice"
            class="re-select"
            data-testid="checkout-list"
            aria-label="Existing checkout"
          >
            <option
              v-for="e in others"
              :key="e.checkout.id"
              :value="e.checkout.id"
              :disabled="e.missing"
            >
              {{ branchName(e.checkout) }} · {{ e.missing ? "Missing" : kind[e.checkout.kind] }} ·
              {{ folder(e.checkout) }}
            </option>
          </select>
        </label>
        <bdi class="path">{{ others.find((e) => e.checkout.id === choice)?.checkout.path }}</bdi>
        <button
          class="re-button"
          data-size="sm"
          data-variant="secondary"
          data-testid="checkout-use"
          :disabled="!choice || busy"
        >
          Use checkout
        </button>
      </form>

      <form v-if="branches.length" class="section group" @submit.prevent="create">
        <div class="row"><GitFork :size="15" /><strong>Isolated worktree</strong></div>
        <label>
          Base branch
          <select
            v-model="base"
            class="re-select"
            aria-label="Base branch"
            data-testid="worktree-base"
          >
            <option v-for="b in branches" :key="b.name" :value="b.name">
              {{ b.name }} · {{ b.tip.slice(0, 7) }}
            </option>
          </select>
        </label>
        <label>
          New branch{{ needsBranch ? "" : " (optional)" }}
          <input
            v-model="branch"
            class="re-input"
            data-testid="worktree-branch"
            aria-label="New branch"
            placeholder="feature/quick-search"
            spellcheck="false"
            :required="needsBranch"
          />
        </label>
        <p>Starts from committed files. Worktrees separate files but can’t contain commands.</p>
        <button
          class="re-button"
          data-size="sm"
          data-variant="brand"
          data-testid="worktree-create"
          :disabled="busy || !selectedBase || (needsBranch && !branch.trim())"
        >
          Create worktree
        </button>
      </form>

      <details
        v-if="manageable.length"
        data-testid="worktree-manage"
        class="section"
        :open="!!entry?.ownership.recovery"
      >
        <summary>Cleanup and recovery</summary>
        <div v-for="e in manageable" :key="e.checkout.id" class="manage group">
          <strong>{{ branchName(e.checkout) }}</strong>
          <bdi class="path">{{ e.checkout.path }}</bdi>
          <p v-if="e.ownership.busy">Writer active. Wait for it to finish.</p>
          <template v-else-if="e.ownership.recovery">
            <p role="alert">
              Writer interrupted. Verify that all processes stopped before recovering access.
            </p>
            <button
              class="re-button"
              data-variant="secondary"
              data-size="sm"
              :disabled="busy"
              @click="recover(e)"
            >
              Recover access
            </button>
          </template>
          <template v-else>
            <p v-if="e.references">
              In use · {{ e.references }} {{ e.references === 1 ? "reference" : "references" }}.
              Detach chats and projects, including archived chats, and finish running jobs first.
            </p>
            <p v-else-if="e.missing">Directory missing. Check the location in Git.</p>
            <p v-else-if="!e.checkout.branch">
              Detached HEAD. Protect any unreferenced commits with a branch before cleanup.
            </p>
            <p v-else>Only a clean worktree can be removed. The branch stays in Git.</p>
            <button
              class="re-button"
              data-variant="ghost"
              data-size="sm"
              data-testid="worktree-remove"
              :disabled="!!e.references || busy || e.missing || !e.checkout.branch"
              @click="remove(e.checkout)"
            >
              <Trash2 :size="14" /> Remove worktree
            </button>
          </template>
        </div>
      </details>
    </template>
  </section>
</template>

<style scoped>
.checkouts,
.group,
.current,
label {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 8px;
  font-size: 13px;
}
.checkouts {
  gap: 13px;
  margin: 0 0 18px;
  overflow-wrap: anywhere;
}
header,
.row {
  display: flex;
  gap: 7px;
  align-items: center;
}
header svg,
.row svg {
  color: var(--accent);
  flex-shrink: 0;
}
h3,
strong,
label,
summary {
  font-weight: 600;
  font-size: 13px;
  margin: 0;
}
header button,
.row button {
  margin-left: auto;
}
button.icon {
  width: 26px;
  height: 26px;
  flex-shrink: 0;
}
.current {
  gap: 5px;
  padding: 9px 11px 12px;
  border: 1px solid color-mix(in srgb, var(--accent) 22%, var(--re-color-border));
  background: color-mix(in srgb, var(--accent) 5%, var(--re-color-bg));
  border-radius: 11px;
}
.section {
  border-top: 1px solid var(--re-color-border);
  padding-top: 13px;
}
summary {
  cursor: pointer;
  padding: 3px 0;
}
.manage {
  margin-top: 12px;
  gap: 6px;
}
.manage button[data-variant="ghost"],
[role="alert"] {
  color: var(--re-color-danger-text);
}
.re-input,
.re-select {
  width: 100%;
  min-width: 0;
  font-size: 13px;
  height: 34px;
  font-weight: 400;
}
.re-button {
  font-size: 12px;
}
.group > button {
  justify-self: start;
}
p,
.path {
  color: var(--re-color-text-muted);
  font-size: 12px;
  line-height: 1.5;
  margin: 0;
}
.path,
pre {
  font-family: ui-monospace, SFMono-Regular, Consolas, monospace;
  font-size: 11.5px;
}
pre {
  background: var(--re-color-bg-muted);
  overflow: auto;
  border-radius: 8px;
  line-height: 1.6;
  margin: 0;
  white-space: pre;
  max-height: 10em;
  padding: 8px 9px;
}
.patch {
  max-height: 45vh;
}
.added {
  color: light-dark(#146d44, #90e2bc);
}
.removed {
  color: var(--re-color-danger-text);
}
.heading {
  font-weight: 650;
  color: var(--re-color-text);
}
.chunk {
  color: var(--accent);
}
</style>
