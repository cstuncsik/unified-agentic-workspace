<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import {
  ArrowUp,
  Brain,
  Paperclip,
  BookOpen,
  ChevronDown,
  CodeXml,
  Settings2,
  Square,
  X,
  Lightbulb,
  ListChecks,
  PenLine,
  Telescope,
  Wrench,
  Shapes,
  Mic,
} from "@lucide/vue";
import { enhanceAutosize } from "@relements/core/behaviors/autosize";

import { byteSize } from "../utils/context";
import { useConfirm } from "../composables/useConfirm";
import FileShelf from "./FileShelf.vue";
import RunOptionsDialog from "./tools/RunOptionsDialog.vue";
import PromptLibrary from "./PromptLibrary.vue";
import VoiceDialog from "./VoiceDialog.vue";
import { useLibraryStore } from "../stores/library";
import { useChatStore } from "../stores/chat";
import { providerLabel } from "../stores/providers";

const chat = useChatStore();
const library = useLibraryStore();
const shelf = ref<InstanceType<typeof FileShelf>>();
const promptsOpen = ref(false);
const dragging = ref(false);
defineEmits<{ providers: []; tools: []; voice: [] }>();
const voiceOpen = ref(false);
watch([() => chat.current?.id, () => chat.editing?.runId], () => {
  voiceOpen.value = false;
});
const toolsOpen = ref(false);
const { confirm } = useConfirm();
const hasTools = computed(() => {
  const options = chat.toolChoice?.options;
  return Boolean(options?.searchId || options?.mcp || options?.delegate || options?.coding);
});
const clearLabel = computed(() =>
  hasTools.value ? "Turn off tools and keep limits" : "Remove limits",
);
async function clearOptions() {
  if (hasTools.value) return chat.clearTools();
  const limits = chat.toolChoice?.options.limits;
  if (!limits) return;
  const warning =
    limits.spendUsd == null
      ? "The shared limits will no longer apply to your next message."
      : `This removes your $${limits.spendUsd} spending cap and all other shared limits for the next message.`;
  if (await confirm(warning, "Remove limits?", "Remove limits")) {
    if (!chat.busy && chat.toolChoice?.options.limits === limits) chat.toolChoice = undefined;
  }
}
const setup = computed(() => {
  const choice = chat.toolChoice;
  if (!choice) return "";
  const { limits, mcp, delegate } = choice.options;
  return [
    choice.search && "Search via " + choice.search,
    mcp && "MCP",
    choice.options.coding && "Git · " + choice.options.coding.mode,
    delegate && "Delegation",
    limits.seconds + "s",
    limits.requests + " requests",
    limits.spendUsd != null && "$" + limits.spendUsd + " cap",
  ]
    .filter(Boolean)
    .join(" · ");
});
const draft = defineModel<string>({ required: true });
// The engine checks the entire request before transmission. Also surface
// the per-message hard limit while editing very large pasted drafts.
const limit = 128 * 1024;
const draftBytes = computed(() =>
  draft.value.length > limit / 4 ? new TextEncoder().encode(draft.value).byteLength : 0,
);
const canSend = computed(
  () => chat.canRun && draftBytes.value <= limit && Boolean(chat.selected && draft.value.trim()),
);
const destination = computed(() => {
  const account = chat.selected?.account;
  return account
    ? `${providerLabel(account.provider)} · ${account.endpoint} · ${account.name}`
    : "";
});
const input = ref<HTMLTextAreaElement>();
const starters = [
  { label: "Brainstorm", icon: Lightbulb, text: "Help me brainstorm ideas for ", color: "amber" },
  { label: "Write", icon: PenLine, text: "Help me write ", color: "blue" },
  { label: "Plan", icon: ListChecks, text: "Create a step-by-step plan for ", color: "green" },
  { label: "Learn", icon: Telescope, text: "Help me understand ", color: "purple" },
  { label: "Code", icon: CodeXml, text: "Help me write code to ", color: "coral" },
];

let autosize: ReturnType<typeof enhanceAutosize> | undefined;
onMounted(() => {
  autosize = enhanceAutosize(input.value);
});
onUnmounted(() => autosize?.destroy());

function focus() {
  // Programmatic draft resets do not fire an input event for the autosize fallback.
  if (!draft.value) input.value?.style.removeProperty("height");
  input.value?.focus();
}

async function start(text: string) {
  if (draft.value) return;
  draft.value = text;
  await nextTick();
  focus();
}
watch(
  () => chat.editing?.runId,
  async () => {
    await nextTick();
    focus();
  },
);
watch(
  [() => chat.current?.id, () => chat.reviewDraft, () => chat.editing?.runId],
  () => {
    // Restore sizing for a programmatic draft change in older webviews.
    autosize?.destroy();
    autosize = enhanceAutosize(input.value);
  },
  { flush: "post" },
);
watch(draft, (value) => {
  if (!value) input.value?.style.removeProperty("height");
});

function usePrompt(text: string) {
  draft.value = [draft.value, text].filter(Boolean).join("\n\n");
  void nextTick(() => {
    autosize?.destroy();
    autosize = enhanceAutosize(input.value);
    focus();
  });
}

function submit() {
  if (!canSend.value) return;
  void chat.submit();
  focus();
}
function enter(event: KeyboardEvent) {
  if (event.shiftKey || event.isComposing || !canSend.value) return;
  event.preventDefault();
  if (!event.repeat) submit();
}

defineExpose({ focus, transfer: (event: DragEvent) => shelf.value?.transfer(event) });
</script>

<template>
  <div class="composer-wrap" :class="{ welcome: !chat.current }">
    <h1 v-if="!chat.current">
      <img src="/uaw.svg" width="46" height="46" alt="" />What’s on your mind?
    </h1>
    <div v-if="chat.recoveryError" class="notice error" role="alert">
      {{ chat.recoveryError }}
      <button
        class="re-button"
        data-variant="secondary"
        :disabled="chat.busy"
        @click="chat.reconnect()"
      >
        Reload chat
      </button>
    </div>
    <div v-else-if="chat.error" class="notice error" role="alert">
      {{ chat.error }}
      <button
        aria-label="Dismiss error"
        class="re-button icon"
        data-variant="ghost"
        @click="chat.error = ''"
      >
        <X :size="16" />
      </button>
    </div>
    <div v-if="library.error" class="notice error" role="alert">
      {{ library.error }}
      <button class="re-button" data-variant="secondary" @click="library.refresh()">Reload</button>
    </div>
    <div
      class="composer"
      data-testid="composer"
      :class="{ dragging }"
      @paste="shelf?.transfer($event)"
      @dragover.prevent="dragging = true"
      @dragleave="dragging = false"
      @drop.stop.prevent="
        dragging = false;
        shelf?.transfer($event);
      "
    >
      <FileShelf ref="shelf" :files="library.current?.files ?? []" />
      <div v-if="chat.editing" class="notice">
        Editing a message · The original will stay available.
        <button
          class="re-button"
          data-variant="ghost"
          :disabled="chat.busy"
          @click="chat.cancelEdit()"
        >
          Cancel edit
        </button>
      </div>
      <div v-else-if="chat.reviewDraft" class="notice">
        Child result added to your draft. Review the message and destination before sending.
      </div>
      <div
        v-if="chat.artifact && !chat.editing"
        class="notice setup revision"
        data-testid="revise-artifact"
      >
        <Shapes :size="15" />
        <span
          >Revise {{ chat.artifact.title }} · v{{ chat.artifact.number }} · Saved source only</span
        >
        <button
          class="re-button icon"
          data-variant="ghost"
          aria-label="Remove artifact from message"
          :disabled="chat.busy"
          @click="chat.artifact = null"
        >
          <X :size="15" />
        </button>
      </div>
      <div v-if="chat.toolChoice" class="notice setup">
        <button
          class="re-button"
          data-variant="ghost"
          :disabled="chat.busy"
          @click="toolsOpen = true"
        >
          <Wrench :size="14" /><span>{{ chat.toolWarning || setup }}</span>
        </button>
        <button
          class="re-button icon"
          data-variant="ghost"
          :aria-label="clearLabel"
          :title="clearLabel"
          :disabled="chat.busy"
          @click="clearOptions"
        >
          <X :size="15" />
        </button>
      </div>
      <textarea
        ref="input"
        v-model="draft"
        class="re-textarea"
        data-autosize
        :rows="chat.current ? 1 : 2"
        aria-label="Message"
        :readonly="chat.busy && !chat.active"
        :aria-describedby="chat.selected ? 'destination' : undefined"
        @keydown.enter="enter"
        placeholder="Write a message…"
      />
      <div
        v-if="draftBytes > 0.8 * limit"
        class="notice"
        :class="{ error: draftBytes > limit }"
        role="status"
      >
        Message · {{ byteSize(draftBytes) }} / {{ byteSize(limit) }}
        {{ draftBytes > limit ? " · Shorten the message to send." : " · Leave room for context." }}
      </div>
      <div class="actions">
        <button
          class="re-button icon"
          data-variant="ghost"
          aria-label="Attach files"
          title="Attach, paste or drop files here · PDF, PNG, JPEG, text, Markdown or code · 8 MiB each"
          :disabled="library.reading"
          @click="shelf?.pick()"
        >
          <Paperclip :size="17" />
        </button>
        <button
          class="re-button icon"
          data-variant="ghost"
          aria-label="Reusable prompts"
          title="Reusable prompts"
          @click="promptsOpen = true"
        >
          <BookOpen :size="17" />
        </button>
        <button
          class="re-button icon"
          data-variant="ghost"
          aria-label="Tools and limits"
          title="Tools and limits"
          :aria-pressed="!!chat.toolChoice"
          :disabled="chat.busy"
          @click="toolsOpen = true"
        >
          <Wrench :size="17" />
        </button>
        <button
          class="re-button icon"
          data-variant="ghost"
          aria-label="Voice input"
          title="Voice input"
          :disabled="chat.busy && !chat.active"
          @click="voiceOpen = true"
        >
          <Mic :size="17" />
        </button>
        <button
          v-if="!chat.models.length"
          class="re-button connect"
          data-variant="ghost"
          aria-label="Connect a provider"
          @click="$emit('providers')"
        >
          <Settings2 :size="16" /> Connect a provider
        </button>
        <template v-else>
          <label class="choice model" :title="destination || 'Choose a model and account'">
            <span aria-hidden="true">{{
              chat.selected
                ? chat.selected.model + " · " + chat.selected.account.name
                : "Choose a model"
            }}</span>
            <select
              :value="chat.selected ? chat.selection : ''"
              :disabled="chat.busy"
              aria-label="Chat model"
              @change="chat.selection = ($event.target as HTMLSelectElement).value"
            >
              <option disabled value="">Choose a model</option>
              <option v-for="item in chat.models" :key="item.key" :value="item.key">
                {{ item.model }} · {{ item.account.name }}
              </option>
            </select>
            <ChevronDown :size="15" />
          </label>
          <label v-if="chat.efforts.length" class="choice reasoning" title="Reasoning effort">
            <Brain :size="15" />
            <select v-model="chat.reasoning" aria-label="Reasoning effort" :disabled="chat.busy">
              <option :value="null">Default</option>
              <option v-for="option in chat.efforts" :key="option" :value="option">
                {{ option }}
              </option>
            </select>
            <ChevronDown :size="15" />
          </label>
        </template>
        <button
          v-if="chat.active"
          class="re-button send"
          data-variant="brand"
          aria-label="Stop response"
          title="Stop response"
          :disabled="chat.stopping"
          @click="chat.stop()"
        >
          <Square :size="14" fill="currentColor" />
        </button>
        <button
          v-else
          class="re-button send"
          data-variant="brand"
          :disabled="!canSend"
          aria-label="Send message"
          title="Send message (Enter)"
          @click="submit"
        >
          <ArrowUp :size="19" />
        </button>
      </div>
    </div>
    <RunOptionsDialog
      v-if="toolsOpen"
      @close="
        toolsOpen = false;
        focus();
      "
      @settings="
        toolsOpen = false;
        $emit('tools');
      "
    />
    <VoiceDialog
      v-if="voiceOpen"
      @use="usePrompt"
      @settings="
        voiceOpen = false;
        $emit('voice');
      "
      @close="
        voiceOpen = false;
        focus();
      "
    />
    <PromptLibrary
      v-if="promptsOpen"
      @use="usePrompt"
      @close="
        promptsOpen = false;
        focus();
      "
    />
    <p v-if="chat.selected" id="destination" class="destination" :title="destination">
      {{ destination }}
    </p>
    <div v-if="!draft && !chat.current" class="starters" role="group" aria-label="Start a draft">
      <button
        v-for="item in starters"
        :key="item.label"
        class="re-button"
        data-variant="secondary"
        @click="start(item.text)"
      >
        <component :is="item.icon" :size="16" :class="item.color" />{{ item.label }}
      </button>
    </div>
    <p v-else-if="!chat.current && !chat.selected" class="note">Drafts are saved on this device.</p>
  </div>
</template>

<style scoped>
.composer-wrap {
  margin: 0 auto;
  width: min(100%, 720px);
  padding: 10px 0 18px;
}
.welcome {
  max-width: 680px;
  margin: auto;
  padding: 24px 0 calc(76px + 6vh);
}
h1 {
  font-family: "Newsreader Variable", Georgia, serif;
  font-size: clamp(2rem, 6cqi, 2.9rem);
  font-weight: 460;
  line-height: 1.12;
  letter-spacing: -0.04em;
  text-align: center;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 0.37em;
  margin-bottom: 28px;
}
h1 img {
  width: 1.05em;
  height: 1.05em;
  margin-top: -0.13em;
}
.composer {
  background: var(--re-color-surface);
  border: 1px solid var(--re-color-border-strong);
  border-radius: 21px;
  padding: 18px 14px 13px;
  box-shadow:
    0 1px 3px #090a1410,
    0 8px 28px #090a140b;
  transition: border-color 0.15s;
}
.composer:focus-within {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--active);
}
.composer.dragging {
  border-color: var(--accent);
  background: var(--active);
}
.actions .icon {
  width: 30px;
  height: 30px;
}
.actions .icon + .icon {
  margin-left: -5px;
}
.re-textarea {
  --re-autosize-max-block-size: min(32vh, 255px);
  min-block-size: 60px;
  width: 100%;
  padding: 0 6px;
  display: block;
  font-size: 16px;
  line-height: 1.55;
  resize: none;
  border: none;
  box-shadow: none;
  background: transparent;
  outline: none;
}
.re-textarea::placeholder {
  color: var(--re-color-text-subtle);
  opacity: 1;
}
.actions,
.choice,
.starters {
  display: flex;
  align-items: center;
  gap: 8px;
}
.actions {
  margin: 9px 0 0;
  color: var(--re-color-text-muted);
  font-size: 13px;
}
.composer-wrap:not(.welcome) .re-textarea {
  min-block-size: 32px;
  --re-autosize-max-block-size: min(22vh, 180px);
}
.choice {
  position: relative;
  min-width: 0;
  border-radius: 8px;
}
.choice:hover,
.choice:focus-within {
  background: var(--re-color-bg-muted);
}
.choice svg {
  pointer-events: none;
  position: absolute;
  right: 5px;
}
.choice svg:first-child {
  left: 6px;
}
.choice select {
  padding: 6px 25px 6px 7px;
  border: none;
  appearance: none;
  background: transparent;
  text-overflow: ellipsis;
  min-width: 0;
  width: 100%;
  border-radius: inherit;
  color: var(--re-color-text);
  font: 500 13px var(--re-font-sans);
  cursor: pointer;
}
.model span {
  display: block;
  padding: 6px 31px 6px 7px;
  visibility: hidden;
  white-space: nowrap;
  overflow: hidden;
  font: 500 13px var(--re-font-sans);
}
.model select {
  position: absolute;
  inset: 0;
}
.choice option {
  background: var(--re-color-surface);
}
.reasoning {
  flex: none;
}
.reasoning select {
  color: var(--re-color-text-muted);
  padding-left: 25px;
  text-transform: capitalize;
}
.connect {
  color: var(--accent);
  font-size: 13px;
  padding-inline: 7px;
}
.notice {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 0 6px 8px;
  font-size: 13px;
  color: var(--re-color-text-muted);
  overflow-wrap: anywhere;
}
.notice button {
  padding-inline: 6px;
  height: 27px;
  font-size: inherit;
}
.setup {
  margin: -7px 0 7px;
  padding: 3px;
  border-radius: 10px;
  background: var(--active);
}
.setup button:first-child,
.actions button[aria-pressed="true"] {
  color: var(--accent);
}
.setup button:first-child {
  min-width: 0;
  height: auto;
  white-space: normal;
  text-align: left;
  font-size: 12px;
  padding-block: 4px;
}
.setup span {
  overflow-wrap: anywhere;
}
.revision {
  color: var(--accent);
  padding-left: 10px;
  font-size: 12px;
}
.revision span {
  flex: 1;
}
.error {
  color: var(--re-color-danger-text);
}
.destination {
  margin: 8px 10px 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  text-align: center;
  font-size: 12px;
  color: var(--re-color-text-muted);
}
.send {
  flex: none;
  margin-left: auto;
  border-radius: 12px;
  padding: 0;
  width: 36px;
  height: 36px;
}
.send svg {
  stroke-width: 2.3;
}
.starters,
.note {
  margin: 19px auto 0;
  justify-content: center;
  flex-wrap: wrap;
}
.starters button {
  font-size: 13px;
  background: transparent;
  color: color-mix(in srgb, var(--re-color-text) 85%, transparent);
  padding: 0 13px;
  height: 35px;
  border-radius: 20px;
  border-color: var(--re-color-border);
  font-weight: 450;
  gap: 7px;
}
.starters button:hover {
  background: var(--re-color-bg-muted);
  border-color: var(--re-color-border-strong);
}
.note {
  text-align: center;
  font-size: 13px;
  line-height: 1.5;
  padding-top: 7px;
  min-height: 35px;
  color: var(--re-color-text-muted);
}
.amber {
  color: light-dark(#ae6b02, #e8b362);
}
.blue {
  color: light-dark(#3774cd, #7caeff);
}
.green {
  color: light-dark(#12806a, #6dccaf);
}
.purple {
  color: light-dark(#8453cd, #b59aff);
}
.coral {
  color: light-dark(#c74a54, #fc909b);
}
@container (width < 490px) {
  .starters {
    max-width: 342px;
  }
}
@container (width < 490px) {
  .actions {
    gap: 5px;
  }
  .reasoning {
    width: 42px;
  }
  .reasoning select {
    padding-inline: 24px 18px;
    color: transparent;
  }
  .reasoning option {
    color: var(--re-color-text);
  }
}
@container (width < 420px) {
  h1 {
    font-size: 7.4cqi;
  }
  .welcome {
    padding-bottom: 50px;
  }
}
</style>
