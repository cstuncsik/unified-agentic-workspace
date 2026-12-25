<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from "vue";
import { useChatStore } from "../stores/chat";
import { useLibraryStore } from "../stores/library";
import {
  ArrowDown,
  CornerDownRight,
  Folder,
  MessageCircleDashed,
  MessageSquare,
  GitFork,
} from "@lucide/vue";
import type { Chat } from "../types/chat";
import ChatTurn from "./ChatTurn.vue";

const props = defineProps<{ conversation: Chat; match?: string }>();
const emit = defineEmits<{ open: [id: string, runId?: string] }>();
const chat = useChatStore();
const library = useLibraryStore();
const viewport = ref<HTMLElement>();
const messages = ref<HTMLElement>();
const following = ref(true);

function trackPosition() {
  const el = viewport.value;
  if (el) following.value = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
}

function latest() {
  const el = viewport.value;
  if (el) el.scrollTop = el.scrollHeight;
  following.value = true;
}

// Keep the end visible when the side panels, composer or fonts change the
// wrapping of a reply. Do not disturb readers who scrolled back.
let observer: ResizeObserver;
function reveal() {
  if (!props.match) return;
  const match = Array.from(messages.value?.querySelectorAll("article") ?? []).find(
    (el) => el.dataset.run === props.match,
  );
  if (!match) return;
  match.focus({ preventScroll: true });
  match.scrollIntoView?.({ block: "center" });
  trackPosition();
}
watch(() => props.match, reveal, { flush: "post" });
onMounted(() => {
  latest();
  reveal();
  observer = new ResizeObserver(() => {
    if (following.value) latest();
  });
  observer.observe(viewport.value!);
  observer.observe(messages.value!);
});
onUnmounted(() => observer.disconnect());
watch(
  () => props.conversation,
  (chat, old) => {
    // A short response can finish before the browser emits the scroll
    // event from the pending snapshot. Pin now, before that event measures
    // the new content and mistakes the additional height for a scrollback.
    const last = chat.turns[chat.turns.length - 1];
    const started =
      last?.runId !== old.turns[old.turns.length - 1]?.runId &&
      (last?.status === "pending" || chat.turns.length > old.turns.length);
    if (following.value || chat.id !== old.id || started) latest();
  },
  { flush: "post" },
);
</script>

<template>
  <div class="transcript">
    <section ref="viewport" tabindex="0" aria-label="Conversation" @scroll="trackPosition">
      <div ref="messages" class="messages">
        <div v-if="!conversation.turns.length" class="empty">
          <template v-if="chat.summary?.temporary">
            <MessageCircleDashed :size="25" />
            <h2>Temporary chat</h2>
            <p>Saved on this device. This chat won’t read or write personal or project memory.</p>
          </template>
          <template v-else-if="chat.summary?.parentId">
            <CornerDownRight :size="25" />
            <h2>New child chat</h2>
            <p>Start a separate conversation. The parent’s messages stay in the parent chat.</p>
          </template>
          <template v-else-if="library.current?.project">
            <Folder :size="25" />
            <h2>{{ library.current.project.name }}</h2>
            <p>Ask a question or add files for this chat.</p>
            <button
              class="re-button project"
              data-variant="ghost"
              @click="library.projectSheet = library.current.project.id"
            >
              Manage project
            </button>
          </template>
          <template v-else>
            <MessageSquare :size="25" />
            <h2>New chat</h2>
            <p>Files added here are available only in this chat and its forks.</p>
          </template>
        </div>
        <template v-for="(turn, index) in conversation.turns" :key="turn.variants[0]">
          <ChatTurn :turn="turn" @open="(id, run) => emit('open', id, run)" />
          <div v-if="turn.inherited && !conversation.turns[index + 1]?.inherited" class="fork">
            <GitFork :size="15" /> Forked here · Saved history above
          </div>
        </template>
      </div>
    </section>
    <button
      v-if="!following"
      class="re-button icon"
      data-variant="secondary"
      aria-label="Scroll to latest message"
      title="Scroll to latest message"
      @click="latest"
    >
      <ArrowDown :size="16" />
    </button>
  </div>
</template>

<style scoped>
.transcript {
  flex: 1;
  min-height: 0;
  position: relative;
  min-width: 0;
}
section {
  height: 100%;
  overflow-y: auto;
  padding-inline: 8px;
}
section:focus-visible {
  outline-offset: -2px;
}
.messages {
  /* Keep WebKit's multiline selection highlight inside the message column. */
  position: relative;
  max-width: 704px;
  margin: auto;
  padding-block: 10px;
}
.fork {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  margin-block: 24px;
  color: var(--accent);
  font-size: 12px;
  font-weight: 550;
}
.fork::before,
.fork::after {
  content: "";
  flex: 1;
  height: 1px;
  background: var(--re-color-border);
}
.empty {
  margin: 16vh auto 0;
  max-width: 310px;
  text-align: center;
  color: var(--re-color-text-muted);
  line-height: 1.6;
}
.empty svg {
  color: var(--accent);
}
h2 {
  color: var(--re-color-text);
  font:
    480 28px/1.3 "Newsreader Variable",
    Georgia,
    serif;
  margin-block: 10px 6px;
}
.project {
  margin-top: 8px;
  color: var(--accent);
  font-size: 13px;
}
h2 {
  overflow-wrap: anywhere;
}
button.icon {
  position: absolute;
  left: 50%;
  transform: translateX(-50%);
  bottom: 8px;
  border-radius: 50%;
  box-shadow: 0 2px 10px #090a1420;
}
</style>
