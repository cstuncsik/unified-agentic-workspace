<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, ref } from "vue";
import GithubSettings from "./github/GithubSettings.vue";
import UpdateSettings from "./UpdateSettings.vue";
import { useUpdater } from "../composables/useUpdater";
import { RefreshCw, GitPullRequest, Cable, SlidersHorizontal, Wrench, X, Mic } from "@lucide/vue";
import DesktopSettings from "./DesktopSettings.vue";
import { useAppConfigStore } from "../stores/appConfig";
import { useConfirm } from "../composables/useConfirm";
import type { EditConfig } from "../types/appConfig";
import ThemeToggle from "./ThemeToggle.vue";
import ProvidersView from "./ProvidersView.vue";

const ToolsView = defineAsyncComponent(() => import("./tools/ToolsView.vue"));
type Section = "general" | "providers" | "tools" | "github" | "desktop" | "updates";
const props = defineProps<{
  providers?: boolean;
  tools?: boolean;
  voice?: boolean;
  updates?: boolean;
}>();
const updater = useUpdater();
const section = ref<Section>(
  props.updates
    ? "updates"
    : props.voice
      ? "desktop"
      : props.tools
        ? "tools"
        : props.providers
          ? "providers"
          : "general",
);
const desktopView = ref<InstanceType<typeof DesktopSettings>>();
const toolsView = ref<InstanceType<typeof ToolsView>>();
const providersView = ref<InstanceType<typeof ProvidersView>>();
const emit = defineEmits<{ close: [] }>();
const appConfig = useAppConfigStore();
const { confirm } = useConfirm();
const dialog = ref<HTMLDialogElement>();

// The backend supplies the editable adapters. This map only affects presentation.
const labels: Record<string, string> = {
  "claude-code": "Claude Code",
  codex: "Codex",
  gemini: "Gemini",
  custom: "Custom",
};
const agentIds = ref<string[]>([]);
const bins = ref<Record<string, string>>({});
const argsText = ref<Record<string, string>>({});
const fontSize = ref(13);
const submitting = ref(false);
const error = ref("");
const saved = ref(false);
const initial = ref("");
const values = computed(() => JSON.stringify([bins.value, argsText.value, fontSize.value]));
const dirty = computed(() => Boolean(initial.value) && initial.value !== values.value);

onMounted(async () => {
  dialog.value?.showModal();
  try {
    const cfg = await appConfig.getForEdit();
    agentIds.value = Object.keys(cfg.agents);
    for (const id of agentIds.value) {
      bins.value[id] = cfg.agents[id].bin ?? "";
      argsText.value[id] = cfg.agents[id].args.join("\n");
    }
    fontSize.value = cfg.fontSize;
    if (cfg.warning) error.value = `${cfg.warning} Check the file and reopen Settings to edit it.`;
    else initial.value = values.value;
  } catch {
    // Never offer to overwrite a config that could not be loaded.
    error.value =
      "Couldn’t load agent and terminal settings. Reopen Settings in the desktop app to try again.";
  }
});

async function switchTo(next: Section) {
  if (updater.installing || section.value === next) return;
  if (desktopView.value && !(await desktopView.value.canLeave())) return;
  if (providersView.value && !(await providersView.value.canLeave())) return;
  if (toolsView.value && !(await toolsView.value.canLeave())) return;
  section.value = next;
}

async function close() {
  if (updater.installing || submitting.value) return;
  if (desktopView.value && !(await desktopView.value.canLeave())) return;
  if (toolsView.value && !(await toolsView.value.canLeave())) return;
  if (providersView.value && !(await providersView.value.canLeave())) return;
  if (
    dirty.value &&
    !(await confirm(
      "Your agent and terminal edits haven’t been saved.",
      "Discard changes?",
      "Discard",
    ))
  )
    return;
  dialog.value?.close();
}

async function save() {
  if (!dirty.value || submitting.value) return;
  if (!Number.isInteger(fontSize.value) || fontSize.value < 6 || fontSize.value > 72) {
    error.value = "Font size must be a whole number from 6 to 72.";
    return;
  }
  const edits: EditConfig = { agents: {}, fontSize: fontSize.value };
  for (const id of agentIds.value) {
    edits.agents[id] = {
      bin: bins.value[id].trim() || null,
      args: argsText.value[id]
        .split("\n")
        .map((s) => s.trim())
        .filter(Boolean),
    };
  }
  submitting.value = true;
  error.value = "";
  const res = await appConfig.save(edits);
  submitting.value = false;
  if (res.ok) {
    initial.value = values.value;
    saved.value = true;
  } else error.value = res.error;
}
</script>

<template>
  <dialog
    ref="dialog"
    class="re-dialog"
    aria-labelledby="settings-title"
    data-testid="settings-view"
    @cancel.prevent="close"
    @close="emit('close')"
  >
    <header class="re-dialog__header">
      <h2 id="settings-title">Settings</h2>
      <button
        class="re-button icon"
        data-variant="ghost"
        aria-label="Close settings"
        :disabled="updater.installing"
        @click="close"
      >
        <X :size="18" />
      </button>
    </header>
    <nav aria-label="Settings sections" :inert="updater.installing || undefined">
      <button
        class="re-button"
        data-variant="ghost"
        :aria-pressed="section === 'general'"
        @click="switchTo('general')"
      >
        <SlidersHorizontal :size="16" /> General
      </button>
      <button
        class="re-button"
        data-variant="ghost"
        :aria-pressed="section === 'providers'"
        data-testid="providers-tab"
        @click="switchTo('providers')"
      >
        <Cable :size="16" /> Providers
      </button>
      <button
        class="re-button"
        data-variant="ghost"
        :aria-pressed="section === 'tools'"
        data-testid="tools-tab"
        @click="switchTo('tools')"
      >
        <Wrench :size="16" /> Tools
      </button>
      <button
        class="re-button"
        data-variant="ghost"
        :aria-pressed="section === 'github'"
        data-testid="github-tab"
        @click="switchTo('github')"
      >
        <GitPullRequest :size="16" />GitHub
      </button>
      <button
        class="re-button"
        data-variant="ghost"
        :aria-pressed="section === 'desktop'"
        data-testid="desktop-tab"
        @click="switchTo('desktop')"
      >
        <Mic :size="16" /> Voice &amp; shortcuts
      </button>
      <button
        class="re-button"
        data-variant="ghost"
        :aria-pressed="section === 'updates'"
        data-testid="updates-tab"
        @click="switchTo('updates')"
      >
        <RefreshCw :size="16" /> Updates
      </button>
    </nav>
    <div v-if="section === 'updates'" class="re-dialog__body">
      <UpdateSettings :unsaved="dirty || submitting" />
    </div>
    <div v-else-if="section === 'desktop'" class="re-dialog__body">
      <DesktopSettings ref="desktopView" @providers="switchTo('providers')" />
    </div>
    <div v-else-if="section === 'github'" class="re-dialog__body"><GithubSettings /></div>
    <div v-else-if="section === 'tools'" class="re-dialog__body">
      <ToolsView ref="toolsView" />
    </div>
    <div v-else-if="section === 'providers'" class="re-dialog__body">
      <ProvidersView ref="providersView" />
    </div>
    <div v-else class="re-dialog__body">
      <ThemeToggle />
      <form v-if="initial" id="config" @submit.prevent="save" @input="saved = false">
        <div class="terminal">
          <label for="font-size">Terminal font size</label>
          <input
            id="font-size"
            v-model.number="fontSize"
            class="re-input"
            type="number"
            min="6"
            max="72"
            required
            data-testid="font-size"
            :disabled="submitting"
          />
        </div>
        <h3>External agents</h3>
        <p>
          Use a trusted executable or leave a built-in blank for discovery. Enter one argument per
          line. Keep credentials out of both fields.
        </p>
        <div class="agents">
          <span></span><span>Executable</span><span>Arguments</span>
          <template v-for="id in agentIds" :key="id">
            <strong>{{ labels[id] ?? id }}</strong>
            <input
              v-model="bins[id]"
              class="re-input"
              type="text"
              :disabled="submitting"
              spellcheck="false"
              autocorrect="off"
              autocapitalize="off"
              :placeholder="
                id === 'claude-code' ? 'claude' : id === 'custom' ? 'Absolute path' : id
              "
              :aria-label="`${labels[id] ?? id} executable`"
              :data-testid="`bin-${id}`"
            />
            <textarea
              v-model="argsText[id]"
              class="re-textarea"
              rows="2"
              :disabled="submitting"
              spellcheck="false"
              autocorrect="off"
              autocapitalize="off"
              placeholder="Optional"
              :aria-label="`${labels[id] ?? id} arguments`"
              :data-testid="`args-${id}`"
            />
          </template>
        </div>
      </form>
      <p v-else-if="!error" role="status">Loading settings…</p>
    </div>
    <footer v-if="section === 'general'" class="re-dialog__footer">
      <p v-if="error" role="alert">{{ error }}</p>
      <p v-else role="status">
        {{ saved ? "Settings saved." : "Appearance changes apply immediately." }}
      </p>
      <button
        v-if="initial"
        class="re-button"
        data-variant="brand"
        form="config"
        type="submit"
        :disabled="!dirty || submitting"
        data-testid="settings-save"
      >
        {{ submitting ? "Saving…" : "Save changes" }}
      </button>
    </footer>
  </dialog>
</template>

<style scoped>
.re-dialog {
  width: min(92vw, 736px);
  max-block-size: 92vh;
  margin: auto;
  border-radius: 18px;
  background: var(--re-color-bg);
  container-type: inline-size;
}
header,
footer {
  padding: 14px 24px;
}
h2 {
  font-size: 19px;
  font-weight: 620;
  letter-spacing: -0.035em;
}
nav {
  flex: none;
  padding: 14px 24px 0;
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}
nav button {
  color: var(--re-color-text-muted);
  padding-inline: 10px;
  font-size: 13px;
}
nav button[aria-pressed="true"] {
  color: var(--accent);
  background: var(--active);
}
.re-dialog__body {
  padding: 20px 24px 25px;
}
.terminal {
  border-block: 1px solid var(--re-color-border);
  padding: 18px 0;
  margin: 22px 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.terminal input {
  width: 82px;
}
label,
h3 {
  font-weight: 600;
  font-size: 14px;
}
p,
.agents > span {
  color: var(--re-color-text-muted);
  font-size: 13px;
}
h3 + p {
  margin: 3px 0 14px;
}
.agents {
  display: grid;
  grid-template-columns: 100px repeat(2, minmax(0, 1fr));
  gap: 10px 14px;
  align-items: baseline;
}
.agents strong {
  font-weight: 500;
  font-size: 13px;
}
.re-input,
.re-textarea {
  font-size: 13px;
  border-radius: 8px;
  background: var(--re-color-surface);
  width: 100%;
  min-width: 0;
}
.re-textarea {
  min-height: 52px;
  line-height: 1.4;
  padding-block: 7px;
}
footer {
  justify-content: space-between;
  align-items: center;
  flex-wrap: nowrap;
}
footer p {
  font-size: 12px;
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
@container (width < 530px) {
  nav {
    padding: 12px 14px 0;
    gap: 2px;
  }
  nav button {
    font-size: 13px;
    padding-inline: 9px;
  }
  .re-dialog__body {
    padding: 16px;
  }
  .agents {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .agents strong {
    grid-column: 1/-1;
  }
  .agents span:first-child {
    display: none;
  }
  footer {
    padding: 14px;
  }
}
</style>
