<script setup lang="ts">
import { computed, onUnmounted } from "vue";
import {
  Brain,
  FileText,
  MessageCircle,
  NotebookTabs,
  Settings2,
  Wrench,
  Shapes,
} from "@lucide/vue";
import type { ContextPart, Review } from "../types/chat";
import { toolJson } from "../utils/tools";
import { budget, byteSize } from "../utils/context";

const props = defineProps<{ review: Review; editable?: boolean; automation?: boolean }>();
const excluded = defineModel<string[]>("excluded", { default: () => [] });
const size = computed(() => budget(props.review, excluded.value));
const icons = {
  artifact: Shapes,
  delegatedArtifact: Shapes,
  tool: Wrench,
  instructions: Settings2,
  history: MessageCircle,
  memory: Brain,
  file: FileText,
  passage: NotebookTabs,
};
function artifact(item: ContextPart) {
  return item.kind === "artifact" || item.kind === "delegatedArtifact";
}

// Reference and memory messages include their scope in the wire text.
// Keep it intact and add only provenance that is absent from that text.
function metadata(item: ContextPart) {
  if (item.kind === "memory") return item.label.split(" · ").slice(1).join(" · ");
  if (item.kind === "file" || item.kind === "passage") return "v" + item.version;
}

// Long excerpts scroll independently. Add a tab stop only when there is
// hidden text to read, including after the user resizes the details pane.
function focusOverflow(el: HTMLElement) {
  if (el.scrollHeight > el.clientHeight) el.tabIndex = 0;
  else el.removeAttribute("tabindex");
}
const observer = new ResizeObserver((entries) => {
  for (const entry of entries) focusOverflow(entry.target as HTMLElement);
});
const vScrollable = {
  mounted: (el: HTMLElement) => observer.observe(el),
  updated: focusOverflow,
  unmounted: (el: HTMLElement) => observer.unobserve(el),
};
onUnmounted(() => observer.disconnect());

function toggle(id: string) {
  excluded.value = excluded.value.includes(id)
    ? excluded.value.filter((item) => item !== id)
    : [...excluded.value, id];
}
</script>

<template>
  <div :class="{ compact: !editable }">
    <div
      class="budget"
      data-testid="context-budget"
      :class="{ warning: size.over }"
      aria-live="polite"
    >
      <div>
        Text <span>{{ byteSize(size.bytes) }} / {{ byteSize(review.limit) }}</span>
      </div>
      <div class="track">
        <div :style="{ width: Math.min(100, (size.bytes / review.limit) * 100) + '%' }"></div>
      </div>
      <div v-if="review.imageBytes">
        Images <span>{{ byteSize(size.imageBytes) }} / {{ byteSize(review.imageLimit) }}</span>
      </div>
      <p v-if="size.over" role="alert">
        Over the context limit. Exclude items, shorten your message or start a new chat.
      </p>
    </div>
    <div class="prompt-preview">
      <strong>{{ automation ? "Prompt" : editable ? "New message" : "Draft" }}</strong>
      <p v-if="review.delegatedPrompt">
        This message may contain artifact source from a delegated task. Check the text before
        sending, even in a new chat. Later requests exclude this message and its reply.
      </p>
      <p v-if="review.prompt" v-scrollable class="content">{{ review.prompt }}</p>
      <p v-else>Write a message to find related passages.</p>
    </div>
    <div v-if="review.tools" data-testid="tool-review">
      <h3>
        Tools and limits <span>Policy {{ review.tools.policy }}</span>
      </h3>
      <p v-for="item in review.tools.destinations" :key="item">{{ item }}</p>
      <p>
        {{ review.tools.options.limits.seconds }}s ·
        {{ review.tools.options.limits.requests }} requests ·
        {{ review.tools.options.limits.concurrency }} at once<template
          v-if="review.tools.options.delegate"
        >
          · {{ review.tools.options.limits.children }} children ·
          {{ review.tools.options.limits.depth }} levels</template
        >
        ·
        {{
          review.tools.options.limits.spendUsd == null
            ? "No spending cap"
            : "$" + review.tools.options.limits.spendUsd + " cap"
        }}
      </p>
      <details v-if="review.tools.definitions.length">
        <summary>
          {{ review.tools.definitions.length }}
          {{ review.tools.definitions.length === 1 ? "tool definition" : "tool definitions" }} sent
          to the model
        </summary>
        <pre class="content" v-scrollable>{{ toolJson(review.tools.definitions) }}</pre>
      </details>
      <p v-if="editable && !automation">A new chat keeps the limits and turns off tools.</p>
    </div>
    <template v-if="review.history.length">
      <h3>
        {{
          automation ? "Include on each run" : editable ? "Include in request" : "Context to send"
        }}
        <span>{{ review.history.length - excluded.length }} of {{ review.history.length }}</span>
      </h3>
      <p v-if="automation">
        Only checked sources go to this destination. This selection leaves your chat settings
        unchanged.
      </p>
      <p v-else-if="editable">
        Unchecked messages and files stay excluded in this chat. A new chat sends just your message.
      </p>
      <p v-else>
        Review files, instructions and memory before sending. Earlier replies may still quote
        removed files.
      </p>
      <p v-if="review.history.some(artifact)">
        {{
          automation
            ? "The pinned version is included on each run. Return to Access to remove it."
            : "The selected artifact version is shared once. Excluding it skips the revision request."
        }}
      </p>
      <component
        :is="editable ? 'label' : 'div'"
        v-for="item in review.history"
        :key="item.id"
        class="item"
        data-testid="context-item"
        :data-kind="item.kind"
        :class="{ excluded: excluded.includes(item.id) }"
      >
        <input
          v-if="editable"
          type="checkbox"
          :checked="!excluded.includes(item.id)"
          :disabled="automation && artifact(item)"
          :value="item.id"
          :aria-label="'Include ' + item.label"
          @change="toggle(item.id)"
        />
        <component v-else :is="icons[item.kind]" :size="15" />
        <div class="body">
          <strong
            v-if="
              item.kind === 'history' ||
              item.kind === 'instructions' ||
              item.kind === 'tool' ||
              artifact(item)
            "
            >{{ item.label }}</strong
          >
          <small v-else>{{ metadata(item) }}</small>
          <p v-if="item.content" v-scrollable class="content">{{ item.content }}</p>
          <img v-if="item.image" :src="item.image" :alt="item.label" />
          <p v-if="item.issue && !excluded.includes(item.id)" role="alert">{{ item.issue }}</p>
          <p v-if="editable && !automation && item.issue && !item.image">
            Unchecking this file skips it for this request only.
          </p>
        </div>
      </component>
    </template>
    <p v-else>No earlier messages or other context will be shared.</p>
    <div v-if="review.excluded.length" class="omitted">
      <strong>Previously excluded</strong>
      <p v-for="(label, i) in review.excluded" :key="i">{{ label }}</p>
    </div>
  </div>
</template>

<style scoped>
[data-testid="tool-review"] {
  overflow-wrap: anywhere;
  margin-bottom: 12px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--re-color-border);
}
summary {
  font-size: 13px;
  color: var(--accent);
  cursor: pointer;
  margin-top: 6px;
}
pre.content {
  font:
    12px/1.5 ui-monospace,
    monospace;
  margin: 6px 0;
}
.budget {
  font-size: 12px;
  margin-bottom: 10px;
  font-variant-numeric: tabular-nums;
}
.budget > div,
h3 {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-weight: 550;
}
.track {
  height: 5px;
  border-radius: 5px;
  background: var(--re-color-bg-muted);
  margin-block: 6px;
}
.track > div {
  min-width: 3px;
  border-radius: inherit;
  background: var(--accent);
  height: 100%;
}
.warning .track > div {
  background: var(--re-color-danger-text);
}
.prompt-preview {
  background: var(--re-color-bg-muted);
  border-radius: 11px;
  padding: 10px 13px;
  margin-bottom: 12px;
}
strong,
h3 {
  font-size: 13px;
  font-weight: 600;
}
h3 span,
.item svg {
  color: var(--accent);
}
p {
  font-size: 13px;
  margin-top: 3px;
  line-height: 1.5;
  color: var(--re-color-text-muted);
}
.warning,
[role="alert"] {
  color: var(--re-color-danger-text);
}
.item {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 8px 1px;
  border-bottom: 1px solid var(--re-color-border);
}
.item:last-child {
  border: 0;
}
label {
  cursor: pointer;
}
input {
  accent-color: var(--re-color-accent-600);
  width: 16px;
  height: 16px;
  flex: none;
}
input,
.item svg {
  margin-top: 2px;
}
.body {
  min-width: 0;
  flex: 1;
}
small {
  float: right;
  max-width: 50%;
  margin: 2px 0 1px 8px;
  color: var(--re-color-text-muted);
  font-size: 11px;
}
small + .content::first-line {
  font-size: 13px;
  font-weight: 580;
}
.item .content {
  margin: 0;
  font-size: 13px;
}
.content {
  white-space: pre-wrap;
  color: var(--re-color-text);
  font-size: 14px;
  max-height: 27vh;
  overflow: auto;
  overflow-wrap: anywhere;
}
img {
  display: block;
  max-height: 190px;
  max-width: 100%;
  margin-block: 8px;
  border-radius: 8px;
}
.excluded {
  opacity: 0.65;
}
.excluded .content {
  text-decoration: line-through;
}
.compact .content,
.compact p {
  font-size: 12px;
}
.compact .item {
  gap: 8px;
  padding-block: 9px;
}
.omitted {
  margin-block: 10px;
  color: var(--re-color-text-muted);
}
</style>
