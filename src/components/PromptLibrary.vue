<script setup lang="ts">
import { computed, nextTick, onMounted, ref } from "vue";
import { BookOpen, Pencil, Plus, Trash2, X } from "@lucide/vue";
import { savePrompt, removePrompt } from "../api/library";
import { useLibraryStore } from "../stores/library";
import { useConfirm } from "../composables/useConfirm";
import type { SavedPrompt } from "../types/library";

const emit = defineEmits<{ close: []; use: [text: string] }>();
const library = useLibraryStore();
const { confirm } = useConfirm();
const dialog = ref<HTMLDialogElement>();
const input = ref<HTMLInputElement>();
const editing = ref<SavedPrompt | null>();
const name = ref("");
const body = ref("");
const busy = ref(false);
const error = ref("");
const dirty = computed(
  () => name.value !== (editing.value?.name ?? "") || body.value !== (editing.value?.body ?? ""),
);

onMounted(() => dialog.value?.showModal());

async function edit(prompt: SavedPrompt | null) {
  error.value = "";
  editing.value = prompt;
  name.value = prompt?.name ?? "";
  body.value = prompt?.body ?? "";
  await nextTick();
  input.value?.focus();
}

async function leave() {
  if (busy.value) return;
  if (editing.value === undefined) return dialog.value?.close();
  if (
    dirty.value &&
    !(await confirm("Your prompt hasn’t been saved.", "Discard changes?", "Discard"))
  )
    return;
  editing.value = undefined;
  error.value = "";
}

async function save() {
  if (busy.value || !body.value.trim() || !name.value.trim()) return;
  busy.value = true;
  error.value = "";
  try {
    await savePrompt(editing.value?.id ?? null, name.value, body.value);
    await library.refresh();
    editing.value = undefined;
  } catch (e) {
    error.value = typeof e === "string" ? e : "Couldn’t save this prompt. Try again.";
  } finally {
    busy.value = false;
  }
}

async function remove(prompt: SavedPrompt) {
  if (
    !(await confirm(
      "Messages and drafts that use this prompt are kept.",
      "Delete “" + prompt.name + "”?",
    ))
  )
    return;
  busy.value = true;
  try {
    await removePrompt(prompt.id);
    await library.refresh();
  } catch {
    error.value = "Couldn’t delete this prompt. Try again.";
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <dialog
    ref="dialog"
    class="re-dialog library-dialog"
    aria-labelledby="prompt-title"
    @close="emit('close')"
    @cancel.prevent="leave"
  >
    <header class="re-dialog__header">
      <h2 id="prompt-title">
        <BookOpen :size="19" />
        {{ editing === undefined ? "Reusable prompts" : editing ? "Edit prompt" : "New prompt" }}
      </h2>
      <button class="re-button icon" data-variant="ghost" aria-label="Close prompts" @click="leave">
        <X :size="17" />
      </button>
    </header>
    <div class="re-dialog__body">
      <p v-if="error || library.error" role="alert">{{ error || library.error }}</p>
      <template v-if="editing === undefined">
        <p>
          Choose a prompt to add to your draft. Prompts are saved on this device for use in any
          chat.
        </p>
        <div v-for="prompt in library.current?.prompts" :key="prompt.id" class="item">
          <button
            class="re-button use"
            data-variant="ghost"
            :aria-label="'Use ' + prompt.name"
            @click="
              emit('use', prompt.body);
              dialog?.close();
            "
          >
            <strong>{{ prompt.name }}</strong
            ><span>{{ prompt.body }}</span>
          </button>
          <button
            class="re-button icon"
            data-variant="ghost"
            :aria-label="'Edit ' + prompt.name"
            @click="edit(prompt)"
          >
            <Pencil :size="15" />
          </button>
          <button
            class="re-button icon"
            data-variant="ghost"
            :aria-label="'Delete ' + prompt.name"
            :disabled="busy"
            @click="remove(prompt)"
          >
            <Trash2 :size="15" />
          </button>
        </div>
      </template>
      <form v-else id="prompt-edit" @submit.prevent="save">
        <label
          >Name<input
            ref="input"
            class="re-input"
            aria-label="Prompt name"
            v-model="name"
            maxlength="120"
            required
        /></label>
        <label
          >Prompt<textarea
            class="re-textarea"
            aria-label="Prompt text"
            v-model="body"
            rows="5"
            required
          />
        </label>
      </form>
    </div>
    <footer class="re-dialog__footer">
      <button
        v-if="editing === undefined"
        class="re-button"
        data-variant="brand"
        aria-label="New prompt"
        @click="edit(null)"
      >
        <Plus :size="16" /> New prompt
      </button>
      <template v-else>
        <button class="re-button" data-variant="ghost" :disabled="busy" @click="leave">
          Cancel
        </button>
        <button
          class="re-button"
          data-variant="brand"
          aria-label="Save prompt"
          form="prompt-edit"
          :disabled="busy || !body.trim() || !name.trim()"
        >
          Save prompt
        </button>
      </template>
    </footer>
  </dialog>
</template>

<style scoped>
.item {
  display: flex;
  align-items: center;
  border-top: 1px solid var(--re-color-border);
  margin: 12px 0 0;
  padding-top: 6px;
}
.use {
  flex: 1;
  display: block;
  min-width: 0;
  height: auto;
  text-align: left;
  padding: 9px;
}
.use strong,
.use span {
  display: block;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.use span {
  font-size: 13px;
  font-weight: 420;
  color: var(--re-color-text-muted);
  margin-top: 4px;
}
</style>
