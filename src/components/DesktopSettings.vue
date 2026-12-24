<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { Mic, Keyboard, ArrowUpRight } from "@lucide/vue";
import { useProvidersStore, providerLabel } from "../stores/providers";
import { useConfirm } from "../composables/useConfirm";
import {
  desktopPreferences,
  quitDesktop,
  saveDesktopPreferences,
  speechAccount,
  type DesktopPreferences,
} from "../api/desktop";

const emit = defineEmits<{ providers: [] }>();
const providers = useProvidersStore();
const { confirm } = useConfirm();
const accounts = computed(() => providers.accounts.filter(speechAccount));
const status = ref<Awaited<ReturnType<typeof desktopPreferences>>>();
const accountId = ref("");
const model = ref("");
const enabled = ref(false);
const modifiers = ref("CommandOrControl+Shift");
const key = ref("Space");
const primary = navigator.platform.startsWith("Mac") ? "Command" : "Ctrl";
const keys = ["Space", ..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"];
const busy = ref(false);
const saved = ref(false);
const initial = ref("");
const error = ref("");
const account = computed(() => accounts.value.find((item) => item.id === accountId.value));
const stale = computed(() => {
  const voice = status.value?.preferences.voice;
  return (
    !!voice &&
    !accounts.value.some((a) => a.id === voice.accountId && a.revision === voice.revision)
  );
});
const input = computed<DesktopPreferences>(() => ({
  voice: account.value
    ? { accountId: account.value.id, revision: account.value.revision, model: model.value.trim() }
    : null,
  shortcut: enabled.value ? modifiers.value + "+" + key.value : null,
}));
const dirty = computed(() => !!initial.value && JSON.stringify(input.value) !== initial.value);

onMounted(async () => {
  try {
    status.value = await desktopPreferences();
    const { voice, shortcut } = status.value.preferences;
    if (voice && !stale.value) {
      accountId.value = voice.accountId;
      model.value = voice.model;
    }
    if (shortcut) {
      enabled.value = true;
      modifiers.value = shortcut.slice(0, shortcut.lastIndexOf("+"));
      key.value = shortcut.slice(shortcut.lastIndexOf("+") + 1);
    }
    initial.value = JSON.stringify(input.value);
  } catch {
    error.value = "Couldn’t load desktop preferences. Reopen UAW to try again.";
  }
});

async function canLeave() {
  return (
    !busy.value &&
    (!dirty.value ||
      (await confirm(
        "Your voice and shortcut changes haven’t been saved.",
        "Discard changes?",
        "Discard",
      )))
  );
}
defineExpose({ canLeave });

async function save() {
  if (busy.value || !status.value) return;
  busy.value = true;
  saved.value = false;
  error.value = "";
  try {
    status.value = await saveDesktopPreferences(input.value);
    initial.value = JSON.stringify(input.value);
    saved.value = true;
  } catch (e) {
    error.value = typeof e === "string" ? e : "Couldn’t save these preferences. Try again.";
  } finally {
    busy.value = false;
  }
}

async function quit() {
  if (
    !(await confirm(
      "Active desktop replies and unsaved changes may be interrupted. Enabled automations can still run.",
      "Quit UAW?",
      "Quit UAW",
    ))
  )
    return;
  try {
    await quitDesktop();
  } catch {
    error.value = "Couldn’t quit. Use the operating system’s Quit action.";
  }
}
</script>

<template>
  <form v-if="status" @submit.prevent="save">
    <fieldset :disabled="busy">
      <h3><Mic :size="17" />Voice input</h3>
      <p>Choose where to transcribe recordings, even when chatting with a local model.</p>
      <div class="pair">
        <label
          >Transcription account
          <select
            v-model="accountId"
            class="re-input"
            aria-label="Transcription account"
            @change="model = account?.provider === 'openAi' ? 'gpt-transcribe' : ''"
          >
            <option value="">Off</option>
            <option v-for="a in accounts" :key="a.id" :value="a.id">
              {{ a.name }} · {{ providerLabel(a.provider) }}
            </option>
          </select>
        </label>
        <label
          >Transcription model
          <input
            v-model="model"
            aria-label="Transcription model"
            class="re-input"
            :disabled="!account"
            required
            maxlength="512"
            autocomplete="off"
            spellcheck="false"
            placeholder="Model ID"
          />
        </label>
      </div>
      <p v-if="account" class="target">
        {{ providerLabel(account.provider) }} · {{ account.endpoint }}/audio/transcriptions
      </p>
      <p v-if="stale" role="alert">
        The saved account changed or was removed. Select it again or save with voice off.
      </p>
      <p v-if="!accounts.length">
        Add an OpenAI or compatible account with audio transcription in Providers.
        <button type="button" class="re-button" data-variant="ghost" @click="emit('providers')">
          Providers <ArrowUpRight :size="14" />
        </button>
      </p>
    </fieldset>
    <fieldset :disabled="busy">
      <h3><Keyboard :size="18" />Quick chat</h3>
      <label class="toggle"
        ><input
          v-model="enabled"
          aria-label="Enable global shortcut"
          type="checkbox"
          :disabled="!status.available && !status.preferences.shortcut"
        />
        Enable global shortcut</label
      >
      <div v-if="enabled" class="pair">
        <label
          >Modifiers
          <select
            v-model="modifiers"
            class="re-input"
            aria-label="Shortcut modifiers"
            :disabled="!status.available"
          >
            <option value="CommandOrControl+Shift">{{ primary }} + Shift</option>
            <option value="CommandOrControl+Alt">{{ primary }} + Alt</option>
            <option value="Alt+Shift">Alt + Shift</option>
          </select>
        </label>
        <label
          >Key
          <select
            v-model="key"
            class="re-input"
            aria-label="Shortcut key"
            :disabled="!status.available"
          >
            <option v-for="letter in keys" :key="letter" :value="letter">{{ letter }}</option>
          </select>
        </label>
      </div>
      <p v-if="!status.available" role="alert">
        Shortcuts are unavailable in this desktop session. Use Quick chat in the conversation
        header. Linux requires X11.
      </p>
      <p v-else-if="status.preferences.shortcut && !status.active" role="alert">
        Couldn’t register the saved shortcut. It may be in use. Try again or change the combination.
      </p>
      <p>
        With an active shortcut, closing the window minimizes UAW. The shortcut opens the current
        conversation in a compact window. Quitting UAW turns the shortcut off until you reopen the
        app.
      </p>
    </fieldset>
    <footer>
      <button type="button" class="re-button" data-variant="ghost" :disabled="busy" @click="quit">
        Quit UAW
      </button>
      <span v-if="saved && !dirty" role="status">{{
        status.active ? "Shortcut active" : "Saved"
      }}</span>
      <button
        class="re-button"
        data-variant="brand"
        type="submit"
        :disabled="
          busy ||
          (!!account && !model.trim()) ||
          (!dirty && !stale && !(enabled && status.available && !status.active))
        "
      >
        Save preferences
      </button>
    </footer>
  </form>
  <p v-if="error" role="alert">{{ error }}</p>
</template>

<style scoped>
fieldset {
  padding: 0;
  border: 0;
  margin: 0;
  min-width: 0;
}
fieldset + fieldset {
  margin-top: 20px;
  border-top: 1px solid var(--re-color-border);
  padding-top: 18px;
}
h3,
.toggle,
footer {
  display: flex;
  align-items: center;
  gap: 9px;
}
h3 {
  font-size: 15px;
  font-weight: 600;
}
h3 svg,
.target,
[role="status"] {
  color: var(--accent);
}
p,
footer span {
  font-size: 13px;
  color: var(--re-color-text-muted);
  margin-top: 7px;
  overflow-wrap: anywhere;
}
.pair {
  display: grid;
  grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr);
  gap: 12px;
  margin-top: 14px;
}
label {
  min-width: 0;
  font-size: 13px;
  font-weight: 540;
}
.toggle {
  margin-top: 11px;
  cursor: pointer;
}
.toggle input {
  accent-color: var(--accent);
  width: 16px;
  height: 16px;
  margin: 0;
}
.re-input {
  appearance: auto;
  font: 450 13px var(--re-font-sans);
  border-radius: 9px;
  width: 100%;
  block-size: 38px;
  min-block-size: 38px;
  padding: 0 10px;
  text-overflow: ellipsis;
  margin-top: 6px;
  background: var(--re-color-surface);
}
footer {
  flex-wrap: wrap;
  margin-top: 18px;
  justify-content: flex-end;
}
footer button:first-child {
  margin-right: auto;
}
footer span {
  margin: 0;
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
@container (width < 460px) {
  .pair {
    gap: 7px;
  }
  footer span {
    order: 3;
    flex-basis: 100%;
  }
}
</style>
