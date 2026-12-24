<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Mic, Square, X, AudioLines, ArrowDownLeft } from "@lucide/vue";
import { useProvidersStore, providerLabel } from "../stores/providers";
import {
  desktopPreferences,
  endDictation,
  prepareDictation,
  recordDictation,
  speechAccount,
  type VoiceDestination,
} from "../api/desktop";

const emit = defineEmits<{ close: []; settings: []; use: [text: string] }>();
const providers = useProvidersStore();
const target = ref<VoiceDestination>();
const account = computed(() =>
  providers.accounts.find(
    (a) =>
      speechAccount(a) && a.id === target.value?.accountId && a.revision === target.value.revision,
  ),
);
const dialog = ref<HTMLDialogElement>();
const transcript = ref("");
const editor = ref<HTMLTextAreaElement>();
const stopButton = ref<HTMLButtonElement>();
const phase = ref<"loading" | "ready" | "starting" | "recording" | "transcribing" | "review">(
  "loading",
);
const elapsed = ref(0);
const error = ref("");
let closed = false;
let session: string | undefined;
let timer: number | undefined;

onMounted(async () => {
  dialog.value?.showModal();
  try {
    const { preferences } = await desktopPreferences();
    target.value = preferences.voice ?? undefined;
    if (target.value && !account.value) {
      error.value = "Your transcription account changed. Review it in Settings.";
    }
  } catch {
    error.value = "Couldn’t load voice settings. Reopen the app and try again.";
  } finally {
    phase.value = "ready";
  }
});

function discard(id?: string) {
  if (id)
    void endDictation(id, false).catch(() => {
      // The request may already have terminated. Local state still stays closed.
    });
}
function cancel() {
  closed = true;
  window.clearInterval(timer);
  discard(session);
  session = undefined;
}
function close() {
  cancel();
  dialog.value?.close();
}
onBeforeUnmount(cancel);
watch(account, (next, previous) => {
  if (previous && !next) close();
});

async function start() {
  if (!target.value || !account.value || phase.value !== "ready") return;
  phase.value = "starting";
  error.value = "";
  elapsed.value = 0;
  try {
    const id = await prepareDictation(target.value, account.value.endpoint);
    if (closed) return discard(id);
    session = id;
    const text = await recordDictation(id, () => {
      if (session !== id || closed) return;
      phase.value = "recording";
      const since = Date.now();
      timer = window.setInterval(
        () => (elapsed.value = Math.floor((Date.now() - since) / 1000)),
        500,
      );
      void nextTick(() => stopButton.value?.focus());
    });
    if (closed || session !== id) return;
    transcript.value = text;
    phase.value = "review";
    await nextTick();
    editor.value?.focus();
  } catch (reason) {
    if (closed) return;
    discard(session);
    error.value = typeof reason === "string" ? reason : "Couldn’t complete voice input. Try again.";
    phase.value = "ready";
  } finally {
    window.clearInterval(timer);
    session = undefined;
  }
}

async function transcribe() {
  if (phase.value !== "recording" || !session) return;
  phase.value = "transcribing";
  window.clearInterval(timer);
  const id = session;
  try {
    await endDictation(id, true);
  } catch {
    if (session === id) {
      discard(id);
      error.value = "Couldn’t finish the recording. Discard it and try again.";
    }
  }
}

function use() {
  if (!closed && phase.value === "review" && transcript.value.trim()) {
    emit("use", transcript.value.trim());
    close();
  }
}
</script>

<template>
  <dialog
    ref="dialog"
    class="re-dialog library-dialog"
    aria-labelledby="voice-title"
    @cancel.prevent="close"
    @close="emit('close')"
  >
    <header class="re-dialog__header">
      <h2 id="voice-title">
        <Mic :size="19" />{{ phase === "review" ? "Review transcript" : "Voice input" }}
      </h2>
      <button
        class="re-button icon"
        data-variant="ghost"
        aria-label="Close voice input"
        @click="close"
      >
        <X :size="17" />
      </button>
    </header>
    <div class="re-dialog__body">
      <p v-if="error" role="alert">{{ error }}</p>
      <p v-if="phase === 'loading'" role="status">Loading voice settings…</p>
      <p v-else-if="!account || !target">
        Select a transcription account and model before using the microphone.
      </p>
      <template v-else>
        <section aria-label="Transcription destination">
          <AudioLines :size="21" />
          <div>
            <strong>{{ account.name }} · {{ target.model }}</strong>
            <p>
              {{ providerLabel(account.provider) }} · {{ account.endpoint }}/audio/transcriptions
            </p>
          </div>
        </section>
        <template v-if="phase === 'review'">
          <label
            >Transcript
            <textarea
              ref="editor"
              v-model="transcript"
              class="re-textarea"
              aria-label="Transcript"
              autocomplete="off"
              spellcheck="false"
              autocorrect="off"
              rows="4"
            />
          </label>
          <p>Edit this text before adding it to your draft. You decide when to send the message.</p>
        </template>
        <p v-else-if="phase === 'ready'">
          Audio stays in memory until you choose Stop and transcribe. This sends the recording to
          the account above, even for local chats. Charges may apply. Recordings expire after 90
          seconds.
        </p>
        <p v-else-if="phase === 'starting'" role="status">Waiting for microphone access…</p>
        <template v-else-if="phase === 'recording'">
          <div class="recording" role="status">
            <span></span> Recording <time aria-live="off">{{ elapsed }} / 90 s</time>
          </div>
          <p>
            Stop and transcribe sends this recording to the service above. Discard to keep it
            private.
          </p>
        </template>
        <p v-else role="status">
          Transcribing… Cancel to discard the result. Audio already sent can’t be recalled.
        </p>
      </template>
    </div>
    <footer class="re-dialog__footer">
      <button
        v-if="phase === 'ready'"
        class="re-button settings"
        data-variant="ghost"
        @click="
          close();
          emit('settings');
        "
      >
        Voice settings
      </button>
      <button class="re-button" data-variant="ghost" @click="close">
        {{ phase === "recording" || phase === "review" ? "Discard" : "Cancel" }}
      </button>
      <button
        v-if="phase === 'ready' && account"
        class="re-button"
        data-variant="brand"
        @click="start"
      >
        <Mic :size="16" /> Start recording
      </button>
      <button
        v-if="phase === 'recording'"
        ref="stopButton"
        class="re-button"
        data-variant="brand"
        @click="transcribe"
      >
        <Square :size="14" fill="currentColor" /> Stop and transcribe
      </button>
      <button
        v-if="phase === 'review'"
        class="re-button"
        data-variant="brand"
        :disabled="!transcript.trim()"
        @click="use"
      >
        <ArrowDownLeft :size="16" /> Add to draft
      </button>
    </footer>
  </dialog>
</template>

<style scoped>
dialog {
  width: min(490px, 92vw);
}
section {
  display: flex;
  align-items: center;
  gap: 12px;
  background: var(--re-color-bg-subtle);
  border: 1px solid var(--re-color-border);
  padding: 12px 14px;
  border-radius: 12px;
  margin-bottom: 15px;
}
section strong {
  font-weight: 570;
}
section svg {
  color: var(--accent);
}
section p {
  margin-top: 2px;
  font-size: 12px;
}
.recording {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 15px;
  font-weight: 570;
  color: var(--re-color-danger-text);
  margin-bottom: 8px;
}
.recording span {
  width: 10px;
  height: 10px;
  border-radius: 50%;
  background: currentColor;
}
.recording time {
  margin-left: auto;
  font-variant-numeric: tabular-nums;
}
.settings {
  margin-right: auto;
}
</style>
