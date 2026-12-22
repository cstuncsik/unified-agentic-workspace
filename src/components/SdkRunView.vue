<script setup lang="ts">
import { computed, onMounted } from "vue";
import { useAgentSessionsStore } from "../stores/agentSessions";
import type { AgentSession, SdkEvent } from "../types/agentSession";

const props = defineProps<{ session: AgentSession }>();
const store = useAgentSessionsStore();

// Replay is read-only, including terminal result and error events.
const events = computed(() => store.sdkEvents[props.session.id] ?? []);
onMounted(() => store.loadSdkTranscript(props.session.id));

const tag = (e: SdkEvent) =>
  e.type === "tool"
    ? `🔧 ${e.name ?? "tool"}`
    : e.type === "result"
      ? "✓"
      : e.type === "error"
        ? "✗"
        : "";
const text = (e: SdkEvent) => e.text ?? e.summary ?? e.message ?? "";
</script>

<template>
  <div class="sdk-wrap">
    <p class="muted sdk-model" data-testid="sdk-model">
      Model: {{ session.model_id ?? "Default" }}
    </p>
    <div class="sdk-feed" data-testid="agent-sdk-feed">
      <div
        v-for="(e, i) in events"
        :key="i"
        class="sdk-row"
        data-testid="sdk-event"
        :data-kind="e.type"
      >
        <span class="sdk-row__tag">{{ tag(e) }}</span>
        <span class="sdk-row__text">{{ text(e) }}</span>
      </div>
      <p v-if="events.length === 0" class="muted">Waiting for the agent…</p>
    </div>
  </div>
</template>

<style scoped>
.sdk-wrap {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.sdk-feed {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 0.5rem;
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
}
.sdk-row {
  display: flex;
  gap: 0.5rem;
  font-size: 0.85rem;
}
.sdk-row[data-kind="error"] {
  color: var(--re-color-danger-text);
}
.sdk-row__tag {
  flex-shrink: 0;
}
.sdk-row__text {
  white-space: pre-wrap;
  word-break: break-word;
}
.sdk-model {
  margin: 0;
  padding: 0.25rem 0.5rem;
  font-size: 0.8rem;
}
.muted {
  color: var(--re-color-text-muted);
}
</style>
