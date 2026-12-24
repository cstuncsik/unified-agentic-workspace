<script setup lang="ts">
import { computed, ref } from "vue";
import ChatUsage from "./ChatUsage.vue";
import type { Usage } from "../types/chat";
import MemoryView from "./MemoryView.vue";
import ContextInspector from "./ContextInspector.vue";
import { useChatStore } from "../stores/chat";
import CheckoutPanel from "./CheckoutPanel.vue";
import { defineAsyncComponent } from "vue";
import { useCheckouts } from "../stores/checkouts";
import { GitBranch, Brain, Layers, X } from "@lucide/vue";
import { hint, shortcuts } from "../shortcuts";

const props = defineProps<{ draft: string; usage?: Usage }>();
defineEmits<{ close: [] }>();
const words = computed(() => props.draft.match(/\S+/gu)?.length ?? 0);
const characters = computed(() => Array.from(props.draft).length);
const close = ref<HTMLButtonElement>();
const chat = useChatStore();
const AgentPanel = defineAsyncComponent(() => import("./agents/AgentPanel.vue"));
const checkouts = useCheckouts();
const tab = ref<"context" | "memory" | "git">("context");
const gitTab = ref<HTMLButtonElement>();
defineExpose({
  focus: () => close.value?.focus(),
  git: () => {
    tab.value = "git";
    gitTab.value?.focus();
  },
});
</script>

<template>
  <div class="details">
    <header>
      <h2>Chat details</h2>
      <button
        ref="close"
        class="re-button icon"
        data-variant="ghost"
        aria-label="Close chat details"
        title="Close chat details"
        @click="$emit('close')"
      >
        <X :size="18" />
      </button>
    </header>
    <nav>
      <button
        class="re-button"
        data-variant="ghost"
        :aria-pressed="tab === 'context'"
        aria-label="Context"
        @click="tab = 'context'"
      >
        <Layers :size="15" /> Context
      </button>
      <button
        class="re-button"
        data-variant="ghost"
        :aria-pressed="tab === 'memory'"
        aria-label="Memory"
        @click="tab = 'memory'"
      >
        <Brain :size="15" /> Memory
      </button>
      <button
        v-if="chat.current && !chat.summary?.temporary"
        ref="gitTab"
        class="re-button"
        data-variant="ghost"
        :aria-pressed="tab === 'git'"
        @click="tab = 'git'"
      >
        <GitBranch :size="15" />Git
      </button>
    </nav>
    <template v-if="tab === 'git' && chat.current && !chat.summary?.temporary">
      <CheckoutPanel :chat-id="chat.current.id" :key="chat.current.id" />
      <AgentPanel
        v-if="checkouts.active"
        :chat="chat.current.id"
        :key="chat.current.id + checkouts.active.id"
      />
    </template>
    <MemoryView v-else-if="tab === 'memory'" :key="chat.current?.id" />
    <template v-else>
      <ContextInspector />
      <h3>Current draft</h3>
      <dl>
        <div>
          <dt>Words</dt>
          <dd>{{ words }}</dd>
        </div>
        <div>
          <dt>Characters</dt>
          <dd>{{ characters }}</dd>
        </div>
      </dl>
      <p>Each chat saves its own draft on this device.</p>
      <template v-if="usage">
        <h3>Conversation usage</h3>
        <ChatUsage :usage="usage" total />
        <p>
          Totals include this chat’s variants and partial replies. Inherited turns are excluded.
          Cost estimates may differ from your bill.
        </p>
      </template>
      <h3>Keyboard shortcuts</h3>
      <dl>
        <div>
          <dt>Send message</dt>
          <dd><kbd>Enter</kbd></dd>
        </div>
        <div>
          <dt>New line</dt>
          <dd><kbd>Shift+Enter</kbd></dd>
        </div>
        <div v-for="(item, id) in shortcuts" :key="id">
          <dt>{{ item.label }}</dt>
          <dd>
            <kbd>{{ hint(id) }}</kbd>
          </dd>
        </div>
      </dl>
    </template>
  </div>
</template>

<style scoped>
.details {
  height: 100%;
  overflow: auto;
  padding: 0 20px 24px;
  font-size: 13px;
}
header,
dl div {
  display: flex;
  align-items: center;
  justify-content: space-between;
}
header {
  position: sticky;
  top: 0;
  background: var(--re-color-bg-subtle);
  z-index: 1;
  height: 62px;
  margin-right: -7px;
}
nav {
  display: flex;
  margin: 0 0 18px;
  padding: 3px;
  border-radius: 10px;
  background: var(--re-color-bg-muted);
}
nav button {
  min-width: 0;
  flex: 1;
  font-size: 13px;
  height: 31px;
  color: var(--re-color-text-muted);
  padding-inline: 5px;
}
nav button[aria-pressed="true"] {
  color: var(--accent);
  background: var(--re-color-bg);
  box-shadow: 0 1px 3px #090a1412;
}
h2 {
  font-size: 15px;
  font-weight: 600;
}
h3 {
  font-size: 13px;
  margin: 14px 0 10px;
  font-weight: 600;
}
dl div {
  min-height: 33px;
}
dt,
p {
  color: var(--re-color-text-muted);
}
dd {
  font-variant-numeric: tabular-nums;
}
p {
  font-size: 13px;
  line-height: 1.65;
  margin: 12px 0 23px;
  padding-bottom: 23px;
  border-bottom: 1px solid var(--re-color-border);
}
kbd {
  background: var(--re-color-bg-muted);
  border-radius: 5px;
  padding: 3px 6px;
  color: var(--re-color-text);
}
</style>
