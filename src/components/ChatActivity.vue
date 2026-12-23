<script setup lang="ts">
import { computed } from "vue";
import { Check, CircleAlert, Pause, ShieldQuestion, Square, Timer } from "@lucide/vue";
import type { State } from "../utils/chatTree";

const props = defineProps<{ states: State[]; collapsed?: boolean }>();
const labels = {
  approval: "awaiting approval",
  running: "running",
  waiting: "waiting",
  writer: "waiting for checkout",
  streaming: "responding",
  pending: "waiting",
  failed: "failed",
  interrupted: "interrupted",
  stopped: "stopped",
  completed: "completed",
};
const counts = computed(() =>
  (Object.keys(labels) as State[])
    .map((status) => ({ status, count: props.states.filter((state) => state === status).length }))
    .filter(({ count }) => count),
);
const label = computed(() =>
  counts.value.map(({ count, status }) => `${count} ${labels[status]}`).join(" · "),
);
const live = computed(
  () =>
    props.states.filter((status) =>
      ["pending", "streaming", "waiting", "writer", "approval", "running"].includes(status),
    ).length,
);
const first = computed(() => counts.value[0]);
</script>

<template>
  <span
    v-if="first"
    role="img"
    :aria-label="label"
    :title="label"
    data-testid="chat-activity"
    :data-status="first.status"
  >
    <ShieldQuestion v-if="first.status === 'approval'" :size="16" />
    <Timer v-else-if="first.status === 'waiting' || first.status === 'writer'" :size="14" />
    <Check v-else-if="first.status === 'completed'" :size="14" />
    <CircleAlert v-else-if="first.status === 'failed'" :size="14" />
    <Pause v-else-if="first.status === 'interrupted'" :size="13" />
    <Square v-else-if="first.status === 'stopped'" :size="11" />
    <i v-else></i>
    <strong v-if="first.status === 'approval'"
      >Review{{ first.count > 1 ? " · " + first.count : "" }}</strong
    >
    <strong v-else-if="collapsed && live">{{ live }} live</strong>
    <template v-else-if="first.count > 1">{{ first.count }}</template>
  </span>
</template>

<style scoped>
span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  color: var(--re-color-text-muted);
  padding-inline: 3px;
  white-space: nowrap;
}
[data-status="failed"] {
  color: var(--re-color-danger-text);
}
[data-status="approval"] {
  color: light-dark(#945206, #ffbe74);
}
[data-status="running"],
[data-status="waiting"],
[data-status="streaming"],
[data-status="pending"] {
  color: var(--accent);
}
i {
  width: 7px;
  height: 7px;
  margin: 3px;
  border-radius: 50%;
  background: currentColor;
  box-shadow: 0 0 0 4px var(--active);
}
@container (width < 215px) {
  strong {
    display: none;
  }
}
@media (prefers-reduced-motion: no-preference) {
  i {
    animation: pulse 1.25s ease-in-out infinite alternate;
  }
}
@keyframes pulse {
  to {
    box-shadow: 0 0 0 1px var(--active);
  }
}
</style>
