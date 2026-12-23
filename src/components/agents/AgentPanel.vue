<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, ref, watch } from "vue";
import { Terminal, ShieldCheck, Square } from "@lucide/vue";
import { useAgents, inspect, probe, type Inspection, type Report } from "../../stores/agents";

const ManualTerminal = defineAsyncComponent(() => import("./ManualTerminal.vue"));
const props = defineProps<{ chat: string }>();
const agents = useAgents();
const id = ref("");
const preview = ref<Inspection>();
const report = ref<Report>();
const details = ref<HTMLElement>();
const trusted = ref(false);
const manual = ref(false);
const busy = ref(false);
const error = ref("");
const current = computed(() => agents.sessions[props.chat]);
let revision = 0;
const message = (e: unknown) => (typeof e === "string" ? e : "Check the executable in Settings.");
async function review() {
  const mine = ++revision;
  error.value = "";
  agents.errors[props.chat] = "";
  preview.value = report.value = undefined;
  trusted.value = manual.value = false;
  if (!id.value) {
    busy.value = false;
    return;
  }
  busy.value = true;
  try {
    const next = await inspect(props.chat, id.value);
    if (mine === revision) preview.value = next;
  } catch (e) {
    if (mine === revision) error.value = message(e);
  } finally {
    if (mine === revision) busy.value = false;
  }
}
watch([id, () => props.chat], review);
async function check() {
  if (!preview.value || !trusted.value || busy.value) return;
  const mine = revision;
  busy.value = true;
  error.value = "";
  try {
    const next = await probe(props.chat, preview.value, true);
    if (mine === revision) {
      report.value = next;
      await nextTick();
      details.value?.scrollIntoView?.({ block: "nearest" });
    }
  } catch (e) {
    if (mine === revision) error.value = message(e);
  } finally {
    if (mine === revision) busy.value = false;
  }
}
async function start() {
  if (!preview.value || !manual.value || !report.value) return;
  const ready = preview.value;
  preview.value = report.value = undefined;
  manual.value = trusted.value = false;
  await agents.launch(props.chat, ready, true);
}
</script>

<template>
  <section class="agents" aria-label="Installed agents">
    <h3><Terminal :size="15" /> Installed agents</h3>
    <template v-if="current">
      <strong>{{ current.label }} · Manual terminal</strong>
      <bdi class="mono">{{ current.path }}</bdi>
      <ManualTerminal v-if="current.status === 'running'" :chat="chat" />
      <p v-else role="status">
        {{
          current.status === "waiting"
            ? "Waiting for checkout access…"
            : current.status === "starting"
              ? "Checking the checkout…"
              : "Stopping processes…"
        }}
      </p>
      <button
        class="re-button"
        data-size="sm"
        data-variant="secondary"
        :disabled="current.status === 'stopping'"
        @click="agents.stop(chat)"
        data-testid="terminal-stop"
      >
        <Square :size="12" />Stop terminal
      </button>
    </template>
    <template v-else>
      <select
        v-model="id"
        class="re-select"
        data-testid="agent-select"
        aria-label="Installed agent"
        :disabled="busy && !!preview"
      >
        <option value="">Choose an agent…</option>
        <option value="claude-code">Claude Code</option>
        <option value="codex">Codex</option>
        <option value="gemini">Gemini</option>
        <option value="custom">Custom executable</option>
      </select>
      <p v-if="!id">
        Configure executables and arguments in Settings. Agents use their own identity.
      </p>
      <template v-if="preview">
        <bdi class="mono">{{ preview.plan.program }}</bdi>
        <bdi class="mono" v-if="preview.plan.args.length">{{
          JSON.stringify(preview.plan.args)
        }}</bdi>
        <template v-if="!report">
          <p v-if="id === 'custom'">
            A local agent with no arguments can answer one text request in isolation. Other
            executables support manual use only.
          </p>
          <p v-else>
            Check version, command support and available login information outside this repository.
            This runs the CLI as you.
          </p>
          <label
            ><input type="checkbox" v-model="trusted" data-testid="agent-trust" :disabled="busy" />I
            trust this executable and its arguments.</label
          >
          <button
            class="re-button"
            data-variant="secondary"
            data-size="sm"
            data-testid="agent-probe"
            :disabled="busy || !trusted"
            @click="check"
          >
            Check capabilities
          </button>
        </template>
        <template v-else>
          <div ref="details" class="report" data-testid="agent-ready">
            <strong
              ><ShieldCheck v-if="report.restricted" :size="15" />{{
                report.inspected.plan.label
              }}
              · {{ report.inspected.plan.version }}</strong
            >
            <bdi>{{ report.inspected.plan.identity }}</bdi>
            <p>{{ report.inspected.plan.method }}</p>
            <dl>
              <dt>Headless</dt>
              <dd>{{ report.headless ? "Available" : "Unverified" }}</dd>
              <dt>Structured output</dt>
              <dd>{{ report.structured ? "JSON" : "Unverified" }}</dd>
              <dt>Delegation</dt>
              <dd>{{ report.restricted ? "Text only" : "Blocked" }}</dd>
              <dt>Stop</dt>
              <dd>{{ report.cancellation ? "Process tree" : "Unverified" }}</dd>
              <dt>Resume</dt>
              <dd>{{ report.resume ? "CLI only" : "Unavailable" }}</dd>
            </dl>
            <p>{{ report.limitation }}</p>
          </div>
          <details>
            <summary>Manual terminal</summary>
            <bdi class="mono">{{ preview.path }}</bdi>
            <p>
              Uses your CLI login and holds the writer lock here. The CLI can run hooks and
              discovered tools, change files anywhere, access the network and incur charges. UAW
              cannot enforce tool approvals in this terminal.
            </p>
            <p v-if="preview.settings.length">Detected {{ preview.settings.join(", ") }}</p>
            <label
              ><input type="checkbox" data-testid="terminal-consent" v-model="manual" />I trust this
              checkout and authorize this session.</label
            >
            <button
              class="re-button"
              data-variant="secondary"
              data-size="sm"
              data-testid="terminal-start"
              :disabled="!manual"
              @click="start"
            >
              Open terminal
            </button>
          </details>
        </template>
      </template>
      <p v-if="busy" role="status">
        {{ preview ? "Checking capabilities…" : "Verifying executable…" }}
      </p>
      <button
        v-if="id && !busy && (error || !preview)"
        class="re-button"
        data-variant="ghost"
        data-size="sm"
        @click="review"
      >
        Refresh executable
      </button>
    </template>
    <p role="alert" v-if="error || agents.errors[chat]">{{ error || agents.errors[chat] }}</p>
  </section>
</template>

<style scoped>
.agents,
.report,
dl {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 9px;
}
.agents {
  padding: 15px 0;
  border-top: 1px solid var(--re-color-border);
  overflow-wrap: anywhere;
  font-size: 13px;
}
h3,
strong,
label {
  display: flex;
  gap: 7px;
  align-items: center;
}
h3,
strong,
summary {
  font-size: 13px;
  font-weight: 600;
  margin: 0;
}
svg {
  flex-shrink: 0;
  color: var(--accent);
}
button,
select,
label,
p,
dl {
  font-size: 12px;
  line-height: 1.5;
}
select {
  width: 100%;
  height: 34px;
}
button {
  justify-self: start;
}
label {
  align-items: flex-start;
  cursor: pointer;
}
input {
  margin: 3px 0;
  flex-shrink: 0;
  accent-color: var(--accent);
}
p,
dt,
.mono {
  color: var(--re-color-text-muted);
  margin: 0;
}
.mono {
  font:
    11.5px/1.5 ui-monospace,
    SFMono-Regular,
    Consolas,
    monospace;
}
.report {
  border: 1px solid var(--re-color-border);
  border-radius: 11px;
  padding: 11px;
  background: var(--re-color-bg);
  gap: 6px;
}
dl {
  grid-template-columns: minmax(0, 1fr) auto;
  gap: 4px 6px;
  margin: 3px 0;
  padding: 8px 0;
  border-block: 1px solid var(--re-color-border);
}
dd {
  margin: 0;
  text-align: right;
}
details > *:not(summary) {
  display: block;
  margin-top: 10px;
}
details label:not(summary) {
  display: flex;
}
summary {
  cursor: pointer;
  padding: 3px 0;
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
</style>
