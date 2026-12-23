<script setup lang="ts">
import { computed, ref } from "vue";
import ChatUsage from "./ChatUsage.vue";
import type { Usage } from "../types/chat";
import { X } from "@lucide/vue";
import { hint, shortcuts } from "../shortcuts";

const props = defineProps<{ draft: string; usage?: Usage }>();
defineEmits<{ close: [] }>();
const words = computed(() => props.draft.match(/\S+/gu)?.length ?? 0);
const characters = computed(() => Array.from(props.draft).length);
const close = ref<HTMLButtonElement>();
defineExpose({ focus: () => close.value?.focus() });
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
        Totals include this chat’s variants and partial replies. Inherited turns are excluded. Cost
        estimates may differ from your bill.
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
  height: 62px;
  margin-right: -7px;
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
