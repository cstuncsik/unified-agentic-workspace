<script setup lang="ts">
import { computed, ref, useId } from "vue";
import {
  Check,
  Brain,
  FileText,
  ChevronLeft,
  ChevronRight,
  Copy,
  Pencil,
  RotateCcw,
  GitFork,
  CornerLeftUp,
  Shapes,
  SquareArrowOutUpRight,
} from "@lucide/vue";
import MemoryDialog from "./MemoryDialog.vue";
import { useLibraryStore } from "../stores/library";
import { useChatStore } from "../stores/chat";
import { useArtifactsStore } from "../stores/artifacts";
import { providerLabel } from "../stores/providers";
import type { Turn } from "../types/chat";
import { renderMarkdown } from "../utils/markdown";
import ChatUsage from "./ChatUsage.vue";
import ToolAction from "./tools/ToolAction.vue";
import RunBudget from "./tools/RunBudget.vue";

const props = defineProps<{ turn: Turn }>();
const failureId = useId();
const emit = defineEmits<{ open: [id: string, runId?: string] }>();
const chat = useChatStore();
const artifacts = useArtifactsStore();
const library = useLibraryStore();
const remembering = ref(false);
const savedMemory = ref<string>();
const remembered = computed(
  () => savedMemory.value && library.current?.memories.some((m) => m.id === savedMemory.value),
);
const memoryEnabled = computed(
  () => library.current?.personalEnabled || library.current?.project?.memoryEnabled,
);
const files = computed(() =>
  props.turn.sources.filter((source) => source.kind === "file" || source.kind === "passage"),
);
const attached = computed(() => props.turn.sources.find((source) => source.kind === "artifact"));
const links = computed(() => artifacts.links.get(props.turn.runId));
const text = computed(() => props.turn.text);
const html = computed(() => renderMarkdown(text.value, true));
const index = computed(() => props.turn.variants.indexOf(props.turn.runId));
const active = computed(() => chat.active === props.turn.runId);
const status = computed(() =>
  chat.recoveryError && (props.turn.status === "streaming" || props.turn.status === "pending")
    ? "interrupted"
    : props.turn.status,
);
const retry = computed(() =>
  status.value !== "completed" ? "Retry response" : "Regenerate response",
);
const copied = ref("");
const copyError = ref(false);

function fork(role: "user" | "assistant") {
  if (chat.current) void chat.branch(chat.current.id, props.turn.runId + "/" + role);
}

async function copy(text: string, part: string) {
  copyError.value = false;
  try {
    await navigator.clipboard.writeText(text);
    copied.value = part;
    setTimeout(() => (copied.value = ""), 1800);
  } catch {
    copyError.value = true;
  }
}

async function copyCode(event: MouseEvent) {
  const button = event.target;
  if (!(button instanceof HTMLButtonElement)) return;
  const code = button.closest(".code-block")?.querySelector("code");
  if (!code) return;
  await copy(code.textContent ?? "", "code");
  if (copyError.value) return;
  button.textContent = "Copied";
  setTimeout(() => (button.textContent = "Copy code"), 1800);
}
</script>

<template>
  <article :data-status="status" :data-run="turn.runId" tabindex="-1">
    <section aria-label="You" class="user">
      <div class="prompt">{{ turn.prompt }}</div>
      <button
        v-if="attached?.artifactId && attached.sourceId"
        class="re-button document"
        data-variant="ghost"
        data-testid="attached-artifact"
        @click="artifacts.select(attached.artifactId, attached.sourceId)"
      >
        <Shapes :size="15" /><span>{{ attached.label }}</span>
      </button>
      <div
        v-if="files.length"
        data-testid="turn-sources"
        class="sources"
        aria-label="Files sent in this message"
      >
        <span v-for="(file, i) in files" :key="i"
          ><FileText :size="13" /> {{ file.label
          }}<template v-if="file.version > 1"> · v{{ file.version }}</template></span
        >
      </div>
      <div class="actions">
        <small v-if="turn.promptExcluded">Excluded from context</small>
        <button
          class="re-button icon"
          data-variant="ghost"
          aria-label="Copy message"
          title="Copy message"
          @click="copy(turn.prompt, 'prompt')"
        >
          <Check v-if="copied === 'prompt'" :size="15" /><Copy v-else :size="15" />
        </button>
        <button
          v-if="!turn.inherited"
          class="re-button icon"
          data-variant="ghost"
          aria-label="Edit message"
          title="Edit message"
          :disabled="!chat.canRun || Boolean(chat.editing)"
          @click="chat.edit(turn)"
        >
          <Pencil :size="15" />
        </button>
        <button
          class="re-button icon"
          data-variant="ghost"
          aria-label="Fork at message"
          title="Fork through this message, without its reply"
          @click="fork('user')"
        >
          <GitFork :size="15" />
        </button>
      </div>
    </section>
    <section v-if="!turn.promptOnly" aria-label="Assistant" class="assistant">
      <header :title="turn.endpoint">
        <img src="/uaw.svg" width="21" height="21" alt="" />
        <strong>{{ turn.model }}</strong>
        <span
          >{{
            turn.endpoint.startsWith("installed:")
              ? "Installed agent"
              : providerLabel(turn.provider)
          }}
          · {{ turn.accountName }}</span
        >
        <span v-if="turn.reasoning">· {{ turn.reasoning }} reasoning</span>
      </header>
      <button
        v-if="turn.parentChatId && chat.byId.has(turn.parentChatId)"
        class="re-button parent"
        data-size="sm"
        data-variant="ghost"
        @click="emit('open', turn.parentChatId, turn.parentRunId ?? undefined)"
      >
        <CornerLeftUp :size="14" />Delegated by {{ chat.byId.get(turn.parentChatId)?.preview }}
      </button>
      <RunBudget v-if="turn.budget" :budget="turn.budget" />
      <ToolAction
        v-for="call in turn.calls"
        :key="call.id"
        :call="call"
        :active="active"
        @open="(id, run) => emit('open', id, run)"
      />
      <!-- All model markup, including highlighted code, goes through renderMarkdown. -->
      <div v-if="turn.text" class="reply" v-html="html" @click="copyCode"></div>
      <button
        v-for="link in links"
        :key="link.revisionId"
        class="re-button document"
        data-variant="secondary"
        data-testid="artifact-link"
        @click="artifacts.select(link.id, link.revisionId)"
      >
        <Shapes :size="17" />
        <span>{{ link.title }}</span>
        <b>v{{ link.number }}</b>
        <SquareArrowOutUpRight :size="14" />
      </button>
      <p v-if="active" class="stream" role="status">
        <span aria-hidden="true"></span
        >{{
          turn.activity === "writer"
            ? "Waiting for checkout access…"
            : turn.activity === "approval"
              ? "Waiting for your decision…"
              : turn.activity === "waiting"
                ? "Waiting…"
                : turn.activity === "running"
                  ? "Running…"
                  : turn.status === "pending"
                    ? "Waiting for reply…"
                    : "Responding…"
        }}
      </p>
      <p v-else-if="status !== 'completed'" role="status" class="state">
        {{
          status === "stopped"
            ? "Stopped"
            : status === "interrupted"
              ? "Interrupted"
              : "Reply failed"
        }}
      </p>
      <!-- Mount the live region before the provider can return an error.
           The retry button also exposes the reason on a later visit. -->
      <div aria-live="assertive" aria-atomic="true">
        <p v-if="turn.error" :id="failureId" class="failure">{{ turn.error }}</p>
      </div>
      <footer v-if="!active">
        <div class="actions">
          <div
            v-if="turn.variants.length > 1"
            role="group"
            aria-label="Response variants"
            class="variants"
          >
            <button
              class="re-button icon"
              data-variant="ghost"
              aria-label="Previous variant"
              title="Previous variant"
              :disabled="!chat.canRun || Boolean(chat.editing) || index === 0"
              @click="chat.selectVariant(turn.variants[index - 1])"
            >
              <ChevronLeft :size="16" />
            </button>
            <span aria-live="polite">{{ index + 1 }} of {{ turn.variants.length }}</span>
            <button
              class="re-button icon"
              data-variant="ghost"
              aria-label="Next variant"
              title="Next variant"
              :disabled="
                !chat.canRun || Boolean(chat.editing) || index === turn.variants.length - 1
              "
              @click="chat.selectVariant(turn.variants[index + 1])"
            >
              <ChevronRight :size="16" />
            </button>
          </div>
          <button
            v-if="turn.text"
            class="re-button icon"
            data-variant="ghost"
            aria-label="Copy response"
            title="Copy response"
            @click="copy(turn.text, 'reply')"
          >
            <Check v-if="copied === 'reply'" :size="15" /><Copy v-else :size="15" />
          </button>
          <button
            v-if="turn.text && status === 'completed'"
            class="re-button icon"
            data-variant="ghost"
            aria-label="Create artifact from response"
            title="Create artifact from response"
            @click="artifacts.start(turn)"
          >
            <Shapes :size="15" />
          </button>
          <button
            v-if="!turn.inherited"
            class="re-button icon"
            data-variant="ghost"
            :aria-label="retry"
            :aria-describedby="turn.error ? failureId : undefined"
            :title="chat.selected ? retry + ' with ' + chat.selected.model : 'Select a model first'"
            :disabled="!chat.canRun || Boolean(chat.editing) || !chat.selected"
            @click="chat.submit(turn)"
          >
            <RotateCcw :size="15" />
          </button>
          <button
            v-if="turn.text"
            class="re-button icon"
            data-variant="ghost"
            aria-label="Fork at response"
            title="Fork through this response"
            @click="fork('assistant')"
          >
            <GitFork :size="15" />
          </button>
          <button
            v-if="memoryEnabled && !turn.inherited && turn.status === 'completed' && turn.text"
            class="re-button icon"
            data-variant="ghost"
            aria-label="Remember response"
            title="Review text to save as a memory"
            @click="remembering = true"
          >
            <Brain :size="15" />
          </button>
          <button
            v-if="chat.summary?.parentId && !turn.inherited && turn.text"
            class="re-button icon"
            data-variant="ghost"
            aria-label="Return to parent"
            title="Add this result to the parent draft for review"
            @click="chat.returnResult(turn)"
          >
            <CornerLeftUp :size="15" />
          </button>
        </div>
        <small v-if="turn.replyExcluded || links?.length">Excluded from context</small>
        <ChatUsage v-if="!turn.inherited" :usage="turn.usage" />
      </footer>
      <MemoryDialog
        v-if="remembering"
        :turn="turn"
        :project-id="library.current?.project?.memoryEnabled ? library.current.project.id : null"
        @saved="savedMemory = $event"
        @close="remembering = false"
      />
      <small v-if="remembered" role="status">Memory saved. Manage it in Chat details.</small>
      <p v-if="copyError" role="alert">
        Clipboard unavailable. Select the text to copy it manually.
      </p>
    </section>
  </article>
</template>

<style scoped>
article {
  overflow-wrap: anywhere;
  font-size: 15px;
  line-height: 1.65;
}
article:focus {
  box-shadow: none;
  outline: 1px solid var(--accent);
  outline-offset: 6px;
  border-radius: 12px;
}
.parent {
  color: var(--accent);
  font-size: 12px;
  max-width: 100%;
  height: auto;
  min-height: 28px;
  overflow-wrap: anywhere;
  text-align: left;
  white-space: normal;
}
small {
  font-size: 12px;
  color: var(--re-color-text-muted);
  margin-right: 6px;
}
article + article {
  margin-top: 24px;
}
.user {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  margin-bottom: 14px;
}
.sources {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 5px 8px;
  margin-top: 7px;
  color: var(--re-color-text-muted);
  font-size: 12px;
}
.sources span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.prompt {
  white-space: pre-wrap;
  max-width: 87%;
  padding: 11px 17px;
  border-radius: 18px;
  background: var(--re-color-bg-muted);
}
header,
footer,
.actions,
.variants,
.stream {
  display: flex;
  align-items: center;
}
header,
footer {
  flex-wrap: wrap;
  gap: 4px 9px;
}
header {
  font-size: 13px;
  margin-bottom: 10px;
}
header strong {
  font-size: 14px;
  font-weight: 600;
}
header span,
footer,
.state {
  color: var(--re-color-text-muted);
  font-size: 12px;
}
footer {
  align-items: baseline;
  margin: 8px 0 0 -6px;
}
.actions {
  margin-top: 2px;
  flex-wrap: wrap;
}
.document {
  margin-top: 7px;
  gap: 7px;
  max-width: 100%;
  font-size: 13px;
  color: var(--accent);
}
.document span {
  text-overflow: ellipsis;
  overflow: hidden;
  white-space: nowrap;
}
.document b {
  font-size: 12px;
  font-weight: 550;
  color: var(--re-color-text-muted);
}
.assistant .document {
  display: flex;
  margin-top: 12px;
  padding-inline: 12px;
  background: var(--re-color-bg-subtle);
}
.assistant .document:hover {
  background: var(--active);
}
.actions button {
  width: 30px;
  height: 30px;
  border-radius: 8px;
}
.variants {
  font-variant-numeric: tabular-nums;
  gap: 2px;
}
.stream,
.state,
.failure,
[role="alert"] {
  margin-top: 10px;
  font-size: 13px;
}
.stream {
  color: var(--accent);
  gap: 8px;
}
.stream span {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: currentColor;
  animation: pulse 1.2s ease-in-out infinite alternate;
}
@keyframes pulse {
  to {
    opacity: 0.3;
  }
}
.failure,
[role="alert"] {
  color: var(--re-color-danger-text);
}
.reply :deep(:is(p, ul, ol, blockquote, table, pre, .code-block) + *) {
  margin-top: 0.85em;
}
.reply :deep(:is(h1, h2, h3, h4)) {
  font-size: 1.12em;
  letter-spacing: -0.02em;
  margin-bottom: 0.35em;
}
.reply :deep(h1) {
  font-size: 1.32em;
}
.reply :deep(:is(ol, ul)) {
  padding-inline-start: 1.5em;
  margin-block: 0.5em;
}
.reply :deep(a) {
  color: var(--accent);
}
.reply :deep(blockquote) {
  padding-left: 1em;
  border-left: 3px solid var(--re-color-border-strong);
  color: var(--re-color-text-muted);
}
.reply :deep(table) {
  display: block;
  overflow-x: auto;
  white-space: nowrap;
  border-collapse: collapse;
  font-size: 14px;
}
.reply :deep(:is(td, th)) {
  padding: 6px 12px;
  border: 1px solid var(--re-color-border);
}
.reply :deep(code) {
  font:
    0.9em/1.6 ui-monospace,
    monospace;
}
.reply :deep(:not(pre) > code) {
  background: var(--re-color-bg-muted);
  border-radius: 4px;
  padding: 1px 4px;
}
.reply :deep(.code-block),
.reply :deep(pre) {
  border-radius: 12px;
  border: 1px solid var(--re-color-border);
  background: var(--re-color-bg-subtle);
}
.reply :deep(pre) {
  margin: 0;
  overflow: auto;
  padding: 14px 16px;
}
.reply :deep(.code-block pre) {
  border: none;
}
.reply :deep(.code-block > div) {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  align-items: center;
  font: 500 12px var(--re-font-sans);
  padding: 6px 10px 6px 16px;
  border-bottom: 1px solid var(--re-color-border);
  color: var(--re-color-text-muted);
}
.reply :deep(.code-block button) {
  border: none;
  border-radius: 6px;
  background: transparent;
  padding: 5px 7px;
  flex: none;
}
.reply :deep(.code-block button:hover) {
  background: var(--re-color-bg-muted);
}
.reply :deep(:is(.hljs-keyword, .hljs-attr, .hljs-tag, .hljs-built_in)) {
  color: light-dark(#833bad, #c39efa);
}
.reply :deep(:is(.hljs-title, .hljs-number, .hljs-literal)) {
  color: light-dark(#1658ad, #75b5ff);
}
.reply :deep(:is(.hljs-string, .hljs-regexp)) {
  color: light-dark(#08715e, #79d9af);
}
.reply :deep(.hljs-comment) {
  color: var(--re-color-text-muted);
  font-style: italic;
}
</style>
