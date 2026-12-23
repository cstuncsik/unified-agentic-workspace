<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from "vue";
import { ArrowDown } from "@lucide/vue";
import type { Chat } from "../types/chat";
import ChatTurn from "./ChatTurn.vue";

const props = defineProps<{ conversation: Chat }>();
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
onMounted(() => {
  latest();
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
        <ChatTurn v-for="turn in conversation.turns" :key="turn.variants[0]" :turn="turn" />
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
  max-width: 704px;
  margin: auto;
  padding-block: 10px;
}
button {
  position: absolute;
  left: 50%;
  transform: translateX(-50%);
  bottom: 8px;
  border-radius: 50%;
  box-shadow: 0 2px 10px #090a1420;
}
</style>
