<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef } from "vue";
import {
  CalendarClock,
  ChevronLeft,
  ChevronRight,
  Monitor,
  Pause,
  Pencil,
  Play,
  Plus,
  Square,
  X,
} from "@lucide/vue";
import { automationAction, listAutomations } from "../api/automations";
import { useConfirm } from "../composables/useConfirm";
import { useChatStore } from "../stores/chat";
import type { AutomationAction, Automations, Schedule } from "../types/automation";
import { active, modes, runStates, stamp, when } from "../utils/automation";
import AutomationEditor from "./automations/AutomationEditor.vue";
import RunHistory from "./automations/RunHistory.vue";

const emit = defineEmits<{ close: []; open: [id: string, runId?: string] }>();
const chat = useChatStore();
const { confirm } = useConfirm();
const dialog = ref<HTMLDialogElement>();
const body = ref<HTMLElement>();
const editor = ref<InstanceType<typeof AutomationEditor>>();
const editing = shallowRef<Schedule | null>();
const data = shallowRef<Automations>();
const selected = ref("");
const busy = ref(false);
const error = ref("");
const readError = ref("");
const views = computed(
  () =>
    data.value?.schedules.map((schedule) => {
      const runs = data.value!.runs.filter((run) => run.scheduleId === schedule.id);
      return { schedule, runs, current: runs.find(active) };
    }) ?? [],
);
const detail = computed(() => views.value.find((item) => item.schedule.id === selected.value));
const visible = computed(() => (detail.value ? [detail.value] : views.value));
const status = { enabled: "Enabled", paused: "Paused", disabled: "Disabled", finished: "Finished" };
const title = computed(() =>
  editing.value === undefined
    ? detail.value
      ? "Automation details"
      : "Automations"
    : editing.value
      ? "Edit automation"
      : "New automation",
);

// Poll durable state only while this dialog is visible. A late response to a
// read started before a mutation must never replace its newer result.
let timer: ReturnType<typeof setTimeout> | undefined;
let ticket = 0;
let disposed = false;
async function refresh() {
  if (disposed || editing.value !== undefined) return;
  clearTimeout(timer);
  const mine = ++ticket;
  try {
    const next = await listAutomations();
    if (mine !== ticket) return;
    const signature = (snapshot: Automations) =>
      snapshot.runs.map((run) => [run.id, run.status].join()).join();
    if (!data.value || signature(data.value) !== signature(next)) void chat.refreshWorker();
    readError.value = "";
    data.value = next;
  } catch (e) {
    if (mine === ticket)
      readError.value = typeof e === "string" ? e : "Couldn’t read automations. Retrying…";
  } finally {
    if (mine === ticket) timer = setTimeout(refresh, data.value?.runs.some(active) ? 550 : 2500);
  }
}
onMounted(() => {
  dialog.value?.showModal();
  void refresh();
});
onUnmounted(() => {
  disposed = true;
  ++ticket;
  clearTimeout(timer);
});

async function focusPage() {
  await nextTick();
  if (!body.value) return;
  body.value.scrollTop = 0;
  body.value.focus();
}

function show(id = "") {
  selected.value = id;
  error.value = "";
  void focusPage();
}

async function close() {
  if (busy.value || (editor.value && !(await editor.value.cancel()))) return;
  dialog.value?.close();
}
function open(id: string, runId?: string) {
  dialog.value?.close();
  emit("open", id, runId);
}
function edit(schedule: Schedule | null) {
  ++ticket;
  clearTimeout(timer);
  editing.value = schedule;
  void nextTick(() =>
    dialog.value?.querySelector<HTMLInputElement>('[aria-label="Automation name"]')?.focus(),
  );
}
async function finish(id: string) {
  editing.value = undefined;
  await refresh();
  show(id);
}
async function cancel() {
  if (await editor.value?.cancel()) await finish(selected.value);
}

async function act(id: string, action: AutomationAction) {
  if (busy.value) return;
  if (
    action === "retry" &&
    !(await confirm(
      "This starts a new attempt. It may repeat previous actions and charges. Check the destination first.",
      "Retry this run?",
      "Retry",
    ))
  )
    return;
  busy.value = true;
  error.value = "";
  try {
    await automationAction(id, action);
    if (action === "run") show(id);
  } catch (e) {
    error.value =
      typeof e === "string"
        ? e
        : "Couldn’t confirm the change. Check the run history before trying again.";
  } finally {
    await refresh();
    busy.value = false;
  }
}
</script>

<template>
  <dialog
    ref="dialog"
    aria-labelledby="automations-title"
    class="re-dialog library-dialog automations"
    data-testid="automations"
    @cancel.prevent="close"
    @close="emit('close')"
  >
    <header class="re-dialog__header">
      <button
        v-if="detail && editing === undefined"
        class="re-button icon"
        data-variant="ghost"
        aria-label="All automations"
        :disabled="busy"
        @click="show()"
      >
        <ChevronLeft :size="19" />
      </button>
      <h2 id="automations-title"><CalendarClock :size="20" />{{ title }}</h2>
      <button
        class="re-button icon"
        data-variant="ghost"
        aria-label="Close automations"
        :disabled="busy"
        @click="close"
      >
        <X :size="18" />
      </button>
    </header>
    <AutomationEditor
      v-if="editing !== undefined"
      ref="editor"
      :schedule="editing ?? undefined"
      @cancel="cancel"
      @saved="finish"
    />
    <template v-else>
      <p v-if="readError || error" role="alert">{{ error || readError }}</p>
      <div ref="body" tabindex="-1" class="re-dialog__body">
        <p v-if="!data && !readError" role="status">Loading automations…</p>
        <template v-if="data">
          <div v-if="!detail" class="intro">
            <p>Run a prompt on this computer, even after quitting UAW.</p>
            <button
              class="re-button"
              data-variant="brand"
              aria-label="New automation"
              :disabled="busy"
              @click="edit(null)"
            >
              <Plus :size="16" />New automation
            </button>
          </div>
          <div v-if="!views.length" class="empty">
            <CalendarClock :size="38" />
            <h3>Start with a weekday briefing</h3>
            <p>
              Pick a time and a model, review the sources to share and get a chat you can continue.
              New automations start in read-only mode.
            </p>
          </div>
          <section
            v-for="{ schedule, runs, current } in visible"
            :key="schedule.id"
            :class="{ card: !detail }"
            data-testid="schedule"
            :data-state="schedule.state"
          >
            <div class="title">
              <h3 v-if="detail">{{ schedule.plan.name }}</h3>
              <button
                v-else
                class="name"
                :aria-label="'View ' + schedule.plan.name"
                @click="show(schedule.id)"
              >
                <span>{{ schedule.plan.name }}</span
                ><ChevronRight :size="16" />
              </button>
              <span class="badge" :class="{ risk: schedule.plan.mode === 'unrestricted' }">{{
                modes[schedule.plan.mode]
              }}</span>
              <span class="state">{{ status[schedule.state] }}</span>
            </div>
            <p>
              {{ when(schedule.plan.timing) }} ·
              {{ schedule.plan.agent ? "Custom agent" : schedule.plan.model }}
            </p>
            <dl>
              <div>
                <dt>Last run</dt>
                <dd v-if="runs.length">
                  {{ stamp(runs[0].started ?? runs[0].due, schedule.plan.timing.zone) }} ·
                  {{ runStates[runs[0].status] }}
                </dd>
                <dd v-else>None yet</dd>
              </div>
              <div>
                <dt>Next run</dt>
                <dd>
                  {{
                    schedule.next !== null && schedule.state === "enabled"
                      ? stamp(schedule.next, schedule.plan.timing.zone)
                      : "None scheduled"
                  }}
                </dd>
              </div>
            </dl>
            <div class="buttons">
              <button
                v-if="current && !detail"
                class="re-button"
                data-size="sm"
                data-variant="danger"
                :disabled="busy || current.stopRequested"
                @click="act(current.id, 'stop')"
              >
                <Square :size="13" />{{ current.stopRequested ? "Stopping…" : "Stop" }}
              </button>
              <button
                v-if="schedule.state !== 'disabled' && !current"
                class="re-button"
                data-size="sm"
                data-variant="secondary"
                data-testid="automation-run"
                :disabled="busy"
                @click="act(schedule.id, 'run')"
              >
                <Play :size="14" />Run now
              </button>
              <button
                v-if="schedule.state === 'enabled' || schedule.state === 'paused'"
                class="re-button"
                data-size="sm"
                data-variant="ghost"
                :disabled="busy"
                data-testid="automation-pause"
                @click="act(schedule.id, schedule.state === 'enabled' ? 'pause' : 'resume')"
              >
                <Pause v-if="schedule.state === 'enabled'" :size="14" />{{
                  schedule.state === "enabled" ? "Pause" : "Resume"
                }}
              </button>
              <button
                class="re-button"
                data-size="sm"
                data-variant="ghost"
                :disabled="busy || !!current"
                @click="edit(schedule)"
                data-testid="automation-edit"
              >
                <Pencil :size="14" />Edit
              </button>
              <button
                v-if="schedule.state !== 'disabled'"
                class="re-button delete"
                data-size="sm"
                data-variant="ghost"
                data-testid="automation-disable"
                :disabled="busy"
                @click="act(schedule.id, 'disable')"
              >
                Disable
              </button>
            </div>
            <p v-if="current">Pausing or disabling stops active and pending work.</p>
            <p v-if="detail && schedule.state === 'paused'">
              Resume skips times missed while paused, including a one-time run. Use Run now for a
              separate attempt.
            </p>
            <p v-else-if="detail && schedule.state === 'disabled'">
              Edit and save to enable future runs. Times missed while disabled are skipped.
            </p>
            <RunHistory
              v-if="detail"
              :schedule="schedule"
              :runs="runs"
              :busy="busy"
              @open="open"
              @action="act"
            />
          </section>
        </template>
      </div>
      <footer v-if="data?.scheduler" class="availability">
        <Monitor :size="16" />
        <p>{{ data.scheduler }}</p>
      </footer>
    </template>
  </dialog>
</template>
<style scoped>
.automations {
  width: min(720px, 95vw);
  max-block-size: 94vh;
}
.re-dialog__header {
  padding: 14px 20px;
}
h2 {
  flex: 1;
}
.re-dialog__body {
  padding: 20px 24px;
  outline: none;
}
.automations:has(#automation-editor) {
  height: min(850px, 94vh);
}
[role="alert"] {
  margin: 12px 20px 0;
  max-height: 18vh;
  overflow: auto;
}
.intro,
.title,
.buttons,
.availability,
.name {
  display: flex;
  align-items: center;
  gap: 8px;
}
.intro,
.title,
.buttons {
  flex-wrap: wrap;
}
.intro {
  justify-content: space-between;
  gap: 14px;
}
.intro p {
  max-width: 320px;
}
.title {
  margin-bottom: 5px;
}
.title h3,
.name {
  font-size: 17px;
  font-weight: 620;
  letter-spacing: -0.02em;
}
.name {
  background: none;
  border: none;
  padding: 0;
  color: inherit;
  text-align: left;
  cursor: pointer;
  overflow-wrap: anywhere;
}
.name:hover,
.name svg {
  color: var(--accent);
}
.buttons {
  gap: 5px;
  margin: 6px 0;
}
.buttons button {
  font-size: 13px;
  padding-inline: 10px;
}
.state {
  color: var(--re-color-text-muted);
  font-size: 13px;
  margin-left: auto;
}
.badge {
  display: inline-block;
  border-radius: 6px;
  background: var(--active);
  color: var(--accent);
  font-size: 12px;
  padding: 3px 8px;
  font-weight: 600;
}
.risk {
  color: var(--re-color-danger-text);
  background: color-mix(in srgb, var(--re-color-danger-text) 10%, transparent);
}
.card {
  padding: 16px 0 4px;
  margin-top: 14px;
  border-top: var(--re-border-default);
}
dl {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
  margin: 14px 0;
  padding: 12px 14px;
  background: var(--re-color-bg-subtle);
  border-radius: 12px;
  font-size: 13px;
}
dt {
  color: var(--re-color-text-muted);
  font-size: 12px;
  font-weight: 530;
  margin-bottom: 3px;
}
dd {
  font-variant-numeric: tabular-nums;
}
.empty {
  margin: 48px auto;
  width: min(100%, 360px);
  text-align: center;
}
.empty svg {
  color: var(--accent);
}
.empty h3 {
  font-size: 17px;
  margin: 12px 0 7px;
}
.availability {
  padding: 12px 20px;
  background: var(--re-color-bg-subtle);
  border-top: var(--re-border-default);
  color: var(--re-color-text-muted);
  max-height: 22vh;
  overflow: auto;
}
.availability p {
  font-size: 12px;
}
@media (max-width: 540px) {
  .re-dialog__header,
  .re-dialog__body,
  .availability {
    padding: 12px 14px;
  }
  .buttons {
    gap: 4px;
  }
  dl {
    grid-template-columns: 1fr;
  }
}
</style>
