<script setup lang="ts">
import { ArrowUpRight, RotateCcw, Square } from "@lucide/vue";
import type { Occurrence, Schedule } from "../../types/automation";
import { active, modes, runStates, stamp } from "../../utils/automation";
import ToolAction from "../tools/ToolAction.vue";
import ChatUsage from "../ChatUsage.vue";
import RunOutput from "./RunOutput.vue";
import { literal } from "../../utils/tools";

const props = defineProps<{ schedule: Schedule; runs: Occurrence[]; busy: boolean }>();
const emit = defineEmits<{
  open: [id: string, runId?: string];
  action: [id: string, action: "stop" | "retry"];
}>();
const kinds = { manual: "Run now", retry: "Retry", scheduled: "Scheduled" };

function retryable(run: Occurrence) {
  return (
    run.version === props.schedule.version &&
    props.schedule.state !== "disabled" &&
    ["stopped", "failed", "uncertain", "skipped"].includes(run.status) &&
    !props.runs.some(active)
  );
}
</script>
<template>
  <section aria-label="Run history">
    <h3>Run history</h3>
    <p v-if="!runs.length">No runs yet. Run now to see a result before the next scheduled time.</p>
    <details
      v-for="(run, index) in runs"
      :key="run.id"
      class="run"
      data-testid="occurrence"
      :data-state="run.status"
      :open="index === 0 || active(run)"
    >
      <summary>
        <span
          class="status"
          :class="{
            attention: ['approval', 'running', 'waiting'].includes(run.status),
            danger: ['failed', 'uncertain'].includes(run.status),
          }"
          >{{ run.stopRequested && active(run) ? "Stopping…" : runStates[run.status] }}</span
        >
        {{ kinds[run.kind] }} · {{ stamp(run.due, schedule.plan.timing.zone) }}
        <span v-if="run.missed"> · {{ run.missed }} missed</span>
      </summary>
      <div class="detail">
        <div class="row">
          <p>
            v{{ run.version }} ·
            <strong :class="{ danger: run.mode === 'unrestricted' }">{{ modes[run.mode] }}</strong>
          </p>
          <button
            v-if="active(run)"
            class="re-button"
            data-variant="danger"
            data-size="sm"
            data-testid="stop-occurrence"
            :disabled="busy || run.stopRequested"
            @click="emit('action', run.id, 'stop')"
          >
            <Square :size="13" />{{ run.stopRequested ? "Stopping…" : "Stop" }}
          </button>
        </div>
        <p v-if="run.started !== null">
          Started {{ stamp(run.started, schedule.plan.timing.zone) }}
        </p>
        <p v-if="run.finished !== null">
          Ended {{ stamp(run.finished, schedule.plan.timing.zone) }}
        </p>
        <p v-if="run.status === 'approval'" class="notice">
          Review the exact action below. It stays paused until you decide or stop the run.
        </p>
        <p v-if="run.status === 'uncertain' && !run.error" class="notice">
          This run stopped before UAW could confirm the outcome. Check the destination for changes
          or charges before you retry.
        </p>
        <p v-if="run.error" class="issue">{{ literal(run.error) }}</p>
        <ToolAction
          v-for="action in run.actions"
          :key="action.id"
          :call="action"
          :active="run.status === 'approval' && !run.stopRequested"
          @open="(chatId, runId) => emit('open', chatId, runId)"
        />
        <RunOutput v-if="run.output" :text="run.output" />
        <ChatUsage v-if="run.usage" :usage="run.usage" />
        <div v-if="run.chatId || retryable(run)" class="links">
          <button
            v-if="run.chatId"
            class="re-button"
            data-variant="secondary"
            data-size="sm"
            data-testid="open-result"
            :disabled="busy"
            @click="emit('open', run.chatId, run.id)"
          >
            Open chat<ArrowUpRight :size="15" />
          </button>
          <button
            v-if="retryable(run)"
            class="re-button"
            data-variant="ghost"
            data-size="sm"
            data-testid="retry-occurrence"
            :disabled="busy"
            @click="emit('action', run.id, 'retry')"
          >
            <RotateCcw :size="14" />Retry
          </button>
        </div>
      </div>
    </details>
  </section>
</template>
<style scoped>
h3 {
  margin: 18px 0 10px;
}
.run {
  border-top: var(--re-border-default);
}
.run > summary {
  color: var(--re-color-text-muted);
  font-size: 13px;
  padding: 13px 0;
  cursor: pointer;
}
.status {
  color: var(--re-color-text);
  margin: 0 5px;
  font-size: 14px;
  font-weight: 610;
}
.attention {
  color: var(--accent);
}
.detail {
  padding: 0 0 15px;
}
.row,
.links {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 7px;
}
.row {
  justify-content: space-between;
}
.links {
  margin-top: 10px;
}
.danger,
.issue {
  color: var(--re-color-danger-text);
}
.notice,
.issue {
  margin: 10px 0;
  padding: 12px 14px;
  border-radius: 10px;
  background: var(--re-color-bg-subtle);
}
.notice {
  color: var(--re-color-text);
  background: var(--active);
}
.issue {
  background: color-mix(in srgb, var(--re-color-danger-text) 8%, transparent);
}
</style>
