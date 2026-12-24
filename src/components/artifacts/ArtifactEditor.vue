<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onMounted, ref, watch } from "vue";
import {
  ArrowLeft,
  ArrowUpRight,
  Check,
  Copy,
  Download,
  FileDiff,
  History,
  MessageSquarePlus,
  RotateCcw,
  Save,
  TriangleAlert,
} from "@lucide/vue";
import { exportVersion } from "../../api/artifacts";
import { errorMessage, type ArtifactEditor } from "../../stores/artifactEditor";
import { useChatStore } from "../../stores/chat";
import { formats, type Revision } from "../../types/artifact";
import { byteSize } from "../../utils/context";
import { useConfirm } from "../../composables/useConfirm";
import ArtifactComparison from "./ArtifactComparison.vue";
import ArtifactHistory from "./ArtifactHistory.vue";

const ArtifactPreview = defineAsyncComponent(() => import("../ArtifactPreview.vue"));
const props = defineProps<{ editor: ArtifactEditor; pin?: string }>();
const emit = defineEmits<{ open: [id: string, runId: string]; revise: [] }>();
const { state } = props.editor;
const chat = useChatStore();
const { confirm } = useConfirm();
const mode = ref<"source" | "preview" | "history" | "compare">("source");
const pinned = ref(props.pin);
const doc = computed(() => state.doc);
const selected = computed(() => doc.value.revisions.find((r) => r.id === doc.value.selected)!);
const target = computed(() =>
  pinned.value ? doc.value.revisions.find((r) => r.id === pinned.value)! : state.base,
);
const source = computed(() => (pinned.value ? target.value.source : state.source));
const bytes = computed(() => new TextEncoder().encode(source.value).byteLength);
const dirty = computed(() => state.source !== state.base.source);
const editing = computed(() => !pinned.value && mode.value === "source");
const draft = computed(() => !pinned.value && dirty.value);
const proposal = computed(() => {
  const latest = doc.value.revisions[doc.value.revisions.length - 1];
  return latest.conflict && latest.number > selected.value.number ? latest : null;
});
const stale = computed(() => state.base.id !== doc.value.selected);
const compareTo = computed(() => {
  if (dirty.value) return "";
  if (target.value.id !== selected.value.id) return selected.value.id;
  return (
    doc.value.revisions.find((r) => r.id === target.value.base)?.id ??
    doc.value.revisions.find((r) => r.id !== target.value.id)?.id
  );
});
const editor = ref<HTMLTextAreaElement>();
const copied = ref(false);
const exporting = ref(false);

function focusEditor(fromStart = false) {
  void nextTick(() => {
    const el = editor.value;
    if (!el) return;
    el.focus();
    if (fromStart) {
      el.setSelectionRange(0, 0);
      el.scrollTop = 0;
    }
  });
}
onMounted(() => focusEditor(true));

function view(item?: Revision, compare = false) {
  const changed = pinned.value !== item?.id;
  pinned.value = item?.id;
  mode.value = compare ? "compare" : "source";
  if (!compare) focusEditor(changed);
}

watch([source, () => target.value.id], () => {
  copied.value = false;
  // Never run a proposal automatically if it arrives during a preview.
  if (mode.value === "preview") mode.value = "source";
});

function edit(event: Event) {
  const el = event.target as HTMLTextAreaElement;
  if (!editing.value || state.saving) return;
  if (el.value.includes("\0") || new TextEncoder().encode(el.value).byteLength > 256 * 1024) {
    el.value = state.source;
    state.error = "Keep edits within 256 KiB and remove any NUL characters.";
    return;
  }
  state.error = "";
  props.editor.edit(el.value);
}

async function save() {
  if (!draft.value || state.saving) return;
  const saved = await props.editor.commit();
  if (saved) view();
}

async function restore() {
  const restored = await props.editor.commit(target.value.id);
  if (restored) view(dirty.value ? restored : undefined);
}

async function discard() {
  if (
    !(await confirm(
      "Remove the local edits? Saved versions stay available.",
      "Discard draft?",
      "Discard",
    ))
  )
    return;
  props.editor.edit(state.base.source);
  if ((await props.editor.flush()) && !dirty.value) {
    state.base = selected.value;
    state.source = selected.value.source;
    view();
  }
}

function revise() {
  chat.artifact = {
    title: doc.value.title,
    artifactId: doc.value.id,
    revisionId: target.value.id,
    number: target.value.number,
  };
  emit("revise");
}

async function copy() {
  const text = source.value;
  try {
    await navigator.clipboard.writeText(text);
    if (text === source.value) copied.value = true;
  } catch {
    state.error = "Clipboard unavailable. Select the source and copy it manually.";
  }
}

async function download() {
  exporting.value = true;
  state.error = "";
  try {
    const version = target.value;
    if (await exportVersion(doc.value, version.id)) state.notice = `Exported v${version.number}.`;
  } catch (e) {
    state.error = errorMessage(e);
  } finally {
    exporting.value = false;
  }
}

function shortcut(event: KeyboardEvent) {
  if (event.key.toLowerCase() !== "s" || !(event.ctrlKey || event.metaKey) || event.isComposing)
    return;
  event.preventDefault();
  if (!event.repeat) void save();
}
</script>

<template>
  <div class="editor" data-testid="artifact-editor" @keydown="shortcut">
    <div class="bar">
      <fieldset class="re-segmented" data-size="sm" aria-label="Editor mode">
        <label
          v-for="name in ['source', 'preview'] as const"
          :key="name"
          class="re-segmented__option"
        >
          <input
            v-model="mode"
            type="radio"
            name="artifact-mode"
            :value="name"
            :aria-label="name === 'source' ? 'Source' : 'Preview'"
          />
          <span>{{ name === "source" ? "Source" : "Preview" }}</span>
        </label>
      </fieldset>
      <button
        class="re-button icon"
        data-variant="ghost"
        aria-label="Version history"
        :aria-pressed="mode === 'history'"
        title="Version history"
        @click="mode = mode === 'history' ? 'source' : 'history'"
      >
        <History :size="17" />
      </button>
      <button
        class="re-button icon"
        data-variant="ghost"
        aria-label="Copy source"
        :disabled="mode === 'history'"
        :title="copied ? 'Copied' : 'Copy source'"
        @click="copy"
      >
        <Check v-if="copied" :size="16" />
        <Copy v-else :size="16" />
      </button>
      <button
        class="re-button icon"
        data-variant="ghost"
        aria-label="Export version"
        :disabled="draft || exporting || mode === 'history'"
        :title="draft ? 'Save this draft before exporting' : 'Export v' + target.number"
        @click="download"
      >
        <Download :size="17" />
      </button>
    </div>

    <div class="meta">
      <template v-if="mode === 'history'"
        ><strong>Version history</strong> · {{ doc.revisions.length }} saved</template
      >
      <template v-else>
        <strong>{{ formats[target.format] }} · v{{ target.number }}</strong>
        <span v-if="draft" data-testid="artifact-dirty" aria-live="polite">
          {{ state.draftError ? "Unsaved draft" : state.writing ? "Saving draft…" : "Draft saved" }}
        </span>
        <span v-else-if="target.id === selected.id">{{
          pinned ? "Current · Read only" : "Current"
        }}</span>
        <span v-else>Read only</span>
        <button
          v-if="target.runId && target.originLocal"
          class="re-button origin"
          data-variant="ghost"
          aria-label="Go to message"
          :title="
            'Go to message · ' +
            target.destination?.accountName +
            ' · ' +
            target.destination?.endpoint
          "
          @click="emit('open', doc.chatId, target.runId)"
        >
          <span>{{ target.destination?.model }}</span
          ><ArrowUpRight :size="14" />
        </button>
        <span v-else-if="target.runId" class="outside" :title="target.destination?.accountName">
          {{ target.destination?.model }} · Message outside this fork
        </span>
      </template>
    </div>

    <div
      v-if="proposal && !pinned && mode !== 'history'"
      class="banner"
      data-testid="artifact-conflict"
    >
      <TriangleAlert :size="16" />
      <span
        >v{{ proposal.number }} saved separately.
        {{ dirty ? "Your draft is safe." : "v" + selected.number + " is still current." }}</span
      >
      <button
        class="re-button"
        data-size="sm"
        data-variant="secondary"
        aria-label="Compare proposal"
        @click="view(proposal, true)"
      >
        Compare
      </button>
    </div>
    <div v-else-if="stale && !pinned && mode !== 'history'" class="banner">
      <span
        >v{{ selected.number }} is current. Saving these edits creates a separate proposal.</span
      >
      <button
        class="re-button"
        data-size="sm"
        data-variant="secondary"
        @click="view(selected, dirty)"
      >
        Review
      </button>
    </div>

    <div class="paper">
      <ArtifactHistory
        v-if="mode === 'history'"
        :doc="doc"
        @view="view"
        @open="emit('open', doc.chatId, $event)"
      />
      <ArtifactComparison
        v-else-if="mode === 'compare' && compareTo !== undefined"
        :versions="doc.revisions"
        :target="target"
        :compare-to="compareTo"
        :draft="dirty ? state.source : undefined"
      />
      <ArtifactPreview
        v-else-if="mode === 'preview'"
        :key="target.id"
        :source="source"
        :format="target.format"
        :revision-id="target.id"
        @edit="
          mode = 'source';
          focusEditor();
        "
      />
      <textarea
        v-else
        ref="editor"
        :value="source"
        :readonly="!!pinned || state.saving"
        class="re-textarea"
        aria-label="Artifact source"
        :placeholder="
          target.format === 'markdown'
            ? '# Write Markdown…'
            : 'Write or paste ' + formats[target.format] + ' source…'
        "
        autocapitalize="off"
        autocomplete="off"
        autocorrect="off"
        spellcheck="false"
        @input="edit"
      ></textarea>
    </div>
    <div v-if="state.draftError || state.error" role="alert">
      {{ state.draftError || state.error }}
      <template v-if="state.draftError"
        >Save a version to keep your edits separately before quitting.</template
      >
    </div>
    <div v-else-if="state.notice || copied" role="status">
      {{ copied ? "Copied source." : state.notice }}
    </div>

    <div v-if="pinned || mode === 'history' || mode === 'compare'" class="controls">
      <button class="re-button" data-variant="ghost" aria-label="Back to editor" @click="view()">
        <ArrowLeft :size="15" /> {{ dirty ? "Your draft" : "Editor" }}
      </button>
      <button
        v-if="mode !== 'history' && compareTo !== undefined"
        class="re-button"
        data-variant="secondary"
        aria-label="Compare versions"
        :aria-pressed="mode === 'compare'"
        @click="mode = mode === 'compare' ? 'source' : 'compare'"
      >
        <FileDiff :size="15" /> Compare
      </button>
      <button
        v-if="pinned && target.id !== selected.id && mode !== 'history'"
        class="re-button"
        data-variant="brand"
        aria-label="Restore version"
        title="Save a copy as the current version and keep your draft"
        :disabled="state.saving"
        @click="restore"
      >
        <RotateCcw :size="15" /> Restore
      </button>
    </div>
    <div v-if="mode !== 'history'" class="controls">
      <button
        class="re-button ask"
        data-variant="ghost"
        aria-label="Ask model to revise"
        :title="
          chat.editing
            ? 'Finish editing the message first'
            : 'Attach saved v' + target.number + ' to the composer. Draft edits stay here.'
        "
        :disabled="chat.busy || !!chat.editing || state.saving"
        @click="revise"
      >
        <MessageSquarePlus :size="15" /> Revise v{{ target.number }} in chat
      </button>
      <template v-if="!pinned">
        <button
          v-if="draft"
          class="re-button icon"
          data-variant="ghost"
          aria-label="Discard artifact draft"
          title="Discard draft"
          :disabled="state.saving || !!state.draftError"
          @click="discard"
        >
          <RotateCcw :size="15" />
        </button>
        <button
          class="re-button"
          data-variant="brand"
          aria-label="Save version"
          :disabled="!draft || state.saving"
          @click="save"
        >
          <Save :size="15" /> Save version
        </button>
      </template>
      <span v-else>{{ byteSize(bytes) }}</span>
    </div>
  </div>
</template>

<style scoped>
.editor {
  flex: 1;
  min-height: 320px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.bar,
.meta,
.controls,
.banner {
  display: flex;
  align-items: center;
  gap: 5px;
}
.bar {
  gap: 2px;
}
fieldset,
.controls > :first-child {
  margin-right: auto;
}
.re-segmented {
  background: var(--re-color-bg-muted);
}
.re-segmented__option span {
  font-size: 13px;
  padding-inline: 14px;
}
.re-button[aria-pressed="true"],
.ask {
  background: var(--active);
  color: var(--accent);
}
.meta,
.controls > span,
[role="status"] {
  font-size: 12px;
  color: var(--re-color-text-muted);
}
.meta {
  min-height: 25px;
  padding-left: 4px;
  gap: 10px;
}
.meta strong {
  color: var(--re-color-text);
  font-weight: 550;
  flex: none;
}
.meta > span {
  white-space: nowrap;
}
.origin {
  margin-left: auto;
  font-size: 12px;
  padding: 0 5px;
  min-width: 0;
  height: 25px;
  gap: 3px;
}
.outside {
  margin-left: auto;
}
.origin span,
.outside {
  white-space: nowrap;
  text-overflow: ellipsis;
  overflow: hidden;
}
.banner {
  gap: 8px;
  color: light-dark(#7c4a11, #fdd7a6);
  background: light-dark(#fff0d8, #432e1b);
  padding: 9px 11px;
  border-radius: 10px;
  font-size: 12px;
}
.banner span {
  flex: 1;
}
.banner button {
  font-size: 12px;
}
.paper {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 110px;
  border-radius: 13px;
  background: var(--re-color-bg);
  border: 1px solid var(--re-color-border);
  box-shadow: 0 2px 6px #090a1408;
  overflow: hidden;
}
.paper:focus-within {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--active);
}
textarea {
  width: 100%;
  flex: 1;
  background: transparent;
  color: var(--re-color-text);
  border: none;
  padding: 16px;
  resize: none;
  min-height: 0;
  border-radius: inherit;
  font:
    13px/1.7 ui-monospace,
    monospace;
  tab-size: 2;
  box-shadow: none;
  outline: none;
}
[role="alert"] {
  color: var(--re-color-danger-text);
  overflow-wrap: anywhere;
}
.controls {
  flex-wrap: wrap;
}
.controls button {
  gap: 5px;
  padding-inline: 10px;
  font-size: 13px;
  height: 33px;
}
.controls .icon {
  padding-inline: 0;
}
@container (width < 365px) {
  .controls button {
    font-size: 12px;
    padding-inline: 7px;
  }
  .controls .icon {
    width: 25px;
  }
  .controls button:not(.icon) svg {
    display: none;
  }
}
</style>
