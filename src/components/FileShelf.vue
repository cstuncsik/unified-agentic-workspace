<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { FileText, Image, Replace, Settings2, Upload, X } from "@lucide/vue";
import { useConfirm } from "../composables/useConfirm";
import { useChatStore } from "../stores/chat";
import { useLibraryStore } from "../stores/library";
import { importFile, removeFile } from "../api/library";
import type { Source } from "../types/library";
import { byteSize } from "../utils/context";

const props = defineProps<{ files: Source[]; projectId?: string }>();
const emit = defineEmits<{ change: [] }>();
const chat = useChatStore();
const library = useLibraryStore();
const { confirm } = useConfirm();
const input = ref<HTMLInputElement>();
const replacement = ref<Source>();
const processing = ref("");
const error = ref("");
const dragging = ref(false);
const disabled = computed(() => library.reading || Boolean(chat.pending));

watch(
  () => chat.current?.id,
  () => {
    if (!props.projectId) {
      error.value = "";
      replacement.value = undefined;
      processing.value = "";
    }
  },
);

function state(file: Source) {
  if (file.status === "failed") return "Failed";
  if (file.status === "processing") return "Processing";
  if (file.excluded) return "Excluded";
  if (file.excludedPassages)
    return (
      file.excludedPassages +
      (file.excludedPassages === 1 ? " passage excluded" : " passages excluded")
    );
  return file.mode === "direct" ? "Ready" : "Indexed";
}

function pick() {
  if (!disabled.value) input.value?.click();
}

function selected() {
  const files = Array.from(input.value?.files ?? []);
  if (input.value) input.value.value = "";
  void ingest(files);
}

function transfer(event: ClipboardEvent | DragEvent) {
  dragging.value = false;
  const data = "dataTransfer" in event ? event.dataTransfer : event.clipboardData;
  if (!data) return;
  const files = Array.from(data.files);
  if (!files.length) {
    if (!props.projectId) return;
    const text = data.getData("text/plain");
    if (!text) return;
    files.push(new File([text], "Pasted text.txt", { type: "text/plain" }));
  }
  event.preventDefault();
  void ingest(files);
}

// FileReader does the encoding off the input event. For an unreadable or
// oversized replacement, report the failure to the engine so it invalidates
// the old version too. Never send a filesystem path or log a file payload.
function encode(file: File) {
  return new Promise<string>((resolve) => {
    if (file.size > 8 * 1024 * 1024) return resolve("");
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
    reader.onerror = reader.onabort = () => resolve("");
    reader.readAsDataURL(file);
  });
}

async function ingest(files: File[]) {
  if (!files.length) return;
  if (disabled.value || (replacement.value && files.length !== 1)) {
    error.value = disabled.value
      ? "Wait for the current import to finish."
      : "Choose one replacement file.";
    return;
  }
  const projectId = props.projectId ?? null;
  let chatId = projectId ? null : (chat.current?.id ?? null);
  const replace = replacement.value?.id ?? null;
  const failed: string[] = [];
  library.reading = true;
  error.value = "";
  try {
    if (!projectId && !chatId) {
      chatId = (await chat.create(null, false, true)) ?? null;
      if (!chatId) {
        error.value = "Couldn’t prepare this chat for attachments. Try again.";
        return;
      }
    }
    replacement.value = undefined;
    // Pin the whole batch to the owner chosen at drop time. Navigation
    // during extraction must not redirect the next item to a different chat.
    for (const file of files) {
      if (projectId || chatId === chat.current?.id)
        processing.value = file.name + " · " + byteSize(file.size);
      try {
        const data = await encode(file);
        await importFile({ projectId, chatId, replace, name: file.name, size: file.size, data });
      } catch (e) {
        failed.push(file.name + " · " + (typeof e === "string" ? e : "Couldn’t read this file."));
      }
    }
    if (failed.length && (projectId || chatId === chat.current?.id)) error.value = failed.join(" ");
    await library.refresh();
    emit("change");
  } finally {
    library.reading = false;
    processing.value = "";
  }
}

async function remove(file: Source) {
  const effect = file.projectId
    ? "Future requests in this project will no longer use the file. Existing conversation text stays in history."
    : "Future requests in this chat will no longer use the file. Sent copies referenced by saved messages and forks are kept.";
  if (!(await confirm(effect, "Remove “" + file.name + "”?", "Remove"))) return;
  try {
    await removeFile(file.id);
    if (replacement.value?.id === file.id) replacement.value = undefined;
    await library.refresh();
    emit("change");
  } catch {
    error.value = "Couldn’t remove this file. Check your storage and try again.";
  }
}

defineExpose({ pick, transfer });
</script>

<template>
  <div
    class="shelf"
    :class="{ compact: !projectId }"
    :data-testid="projectId ? 'project-files' : undefined"
    @paste="projectId && transfer($event)"
    @dragover.prevent="dragging = true"
    @dragleave="dragging = false"
    @drop="projectId && transfer($event)"
  >
    <input
      ref="input"
      type="file"
      hidden
      :multiple="!replacement"
      :data-testid="projectId ? 'project-file-input' : 'chat-file-input'"
      @change="selected"
    />
    <div v-if="replacement" class="replace">
      <span
        >Replace {{ replacement.name }} · The old version will be retired even if the new file can’t
        be read.</span
      >
      <button
        v-if="!projectId"
        class="re-button"
        data-size="sm"
        data-variant="secondary"
        @click="pick"
      >
        Choose file
      </button>
      <button
        class="re-button icon"
        data-variant="ghost"
        aria-label="Cancel replacement"
        @click="replacement = undefined"
      >
        <X :size="15" />
      </button>
    </div>
    <button
      v-if="projectId"
      class="drop"
      :class="{ dragging }"
      aria-label="Attach project files"
      :disabled="disabled"
      @click="pick"
    >
      <Upload :size="17" />
      <span>{{ replacement ? "Choose replacement" : "Choose files" }}, paste or drop here</span>
    </button>
    <p v-if="projectId" class="formats">
      PDF, PNG, JPEG, text, Markdown or code · Up to 8 MiB each
    </p>
    <p v-if="error" role="alert">{{ error }}</p>
    <p v-if="processing" role="status">Processing {{ processing }}…</p>
    <div
      v-if="files.length"
      class="files"
      :aria-label="projectId ? 'Project files' : 'Attachments'"
    >
      <div
        v-for="file in files"
        :key="file.id"
        class="file"
        :class="{ excluded: file.excluded }"
        data-testid="file-row"
        :data-owner="file.projectId ? 'project' : 'chat'"
        :data-state="file.status"
      >
        <component :is="file.mime.startsWith('image/') ? Image : FileText" :size="17" />
        <div class="info">
          <strong :title="file.name">{{ file.name }}</strong>
          <small>
            {{ file.projectId ? "Project" : "This chat" }} · {{ byteSize(file.size) }} ·
            {{ state(file) }}
            <span v-if="file.version > 1"> · v{{ file.version }}</span>
          </small>
          <p v-if="file.error" role="alert">{{ file.error }}</p>
        </div>
        <template v-if="projectId || file.chatId">
          <button
            class="re-button icon"
            data-variant="ghost"
            :aria-label="'Replace ' + file.name"
            :disabled="disabled"
            title="Replace file"
            @click="replacement = file"
          >
            <Replace :size="15" />
          </button>
          <button
            class="re-button icon"
            data-variant="ghost"
            :aria-label="'Remove ' + file.name"
            :disabled="disabled"
            title="Remove file"
            @click="remove(file)"
          >
            <X :size="15" />
          </button>
        </template>
        <button
          v-else
          class="re-button icon"
          data-variant="ghost"
          :aria-label="'Manage ' + file.name"
          title="Manage project file"
          @click="library.projectSheet = file.projectId"
        >
          <Settings2 :size="15" />
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.shelf {
  font-size: 12px;
  overflow-wrap: anywhere;
}
.drop,
.replace,
.file {
  display: flex;
  align-items: center;
  gap: 8px;
}
.drop {
  width: 100%;
  justify-content: center;
  background: var(--re-color-bg-subtle);
  color: var(--accent);
  border-radius: 11px;
  border: 1px dashed var(--re-color-border-strong);
  font-weight: 520;
  font-size: 13px;
  padding: 14px;
}
.drop:hover,
.drop.dragging {
  background: var(--active);
  border-color: var(--accent);
}
.drop > * {
  pointer-events: none;
}
.replace {
  margin-bottom: 8px;
}
.replace span {
  flex: 1;
}
.shelf .formats {
  font-size: 12px;
  margin: 6px 0;
}
.files {
  max-height: 28vh;
  overflow: auto;
}
.compact .files {
  display: flex;
  flex-wrap: wrap;
  gap: 7px;
  max-height: min(25vh, 150px);
  padding: 0 3px 10px;
}
.file {
  padding: 9px;
  border-bottom: 1px solid var(--re-color-border);
}
.compact .file {
  flex: none;
  max-width: min(290px, 97%);
  border: 1px solid var(--re-color-border);
  border-radius: 12px;
  padding: 6px 5px 6px 10px;
  background: var(--re-color-bg-subtle);
}
@container (width < 480px) {
  .compact .file {
    width: 100%;
    max-width: 100%;
    padding-block: 4px;
  }
}
.file > svg {
  color: var(--accent);
}
.excluded strong {
  color: var(--re-color-text-muted);
  text-decoration: line-through;
}
.info {
  flex: 1;
  min-width: 0;
}
strong {
  display: block;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  font-size: 13px;
  font-weight: 550;
}
small {
  display: block;
  font-size: 11px;
  color: var(--re-color-text-muted);
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
[role="status"] {
  color: var(--accent);
  margin-block: 6px;
}
.icon {
  width: 25px;
  height: 25px;
}
.icon + .icon {
  margin-left: -6px;
}
</style>
