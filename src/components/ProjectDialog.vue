<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from "vue";
import { Folder, MessageSquarePlus, Trash2, X } from "@lucide/vue";
import * as api from "../api/library";
import { useChatStore } from "../stores/chat";
import { useLibraryStore } from "../stores/library";
import { useConfirm } from "../composables/useConfirm";
import type { Library } from "../types/library";
import CheckoutPanel from "./CheckoutPanel.vue";
import { invoke } from "@tauri-apps/api/core";
import FileShelf from "./FileShelf.vue";

const props = defineProps<{ id: string | null }>();
const emit = defineEmits<{ close: []; created: []; open: [id: string] }>();
const dialog = ref<HTMLDialogElement>();
const chat = useChatStore();
const library = useLibraryStore();
const { confirm } = useConfirm();
const name = ref("");
const instructions = ref("");
const original = shallowRef<Library>();
const error = ref("");
const busy = ref(false);
const policy = ref("");
async function coding(mode?: string) {
  if (!props.id) return;
  busy.value = true;
  try {
    policy.value = await invoke<string>("coding_policy", { project: props.id, mode });
  } catch {
    error.value = "Couldn’t verify coding permissions. Reopen this project.";
    policy.value = "";
  } finally {
    busy.value = false;
  }
}
const ready = computed(() => !props.id || Boolean(original.value?.project));
const dirty = computed(
  () =>
    name.value !== (original.value?.project?.name ?? "") ||
    instructions.value !== (original.value?.project?.instructions ?? ""),
);
const members = computed(() => chat.recents.filter((item) => item.projectId === props.id));
const locked = computed(() => busy.value || library.reading);

async function load() {
  if (!props.id) return;
  try {
    original.value = await api.library(null, props.id);
  } catch {
    error.value = "Couldn’t load the project. Close it and try again.";
  }
}

onMounted(async () => {
  dialog.value?.showModal();
  await load();
  await coding();
  const project = original.value?.project;
  if (!project) return;
  name.value = project.name;
  instructions.value = project.instructions;
});

async function leave() {
  if (locked.value) return false;
  if (
    dirty.value &&
    !(await confirm("Your project edits haven’t been saved.", "Discard changes?", "Discard"))
  )
    return false;
  dialog.value?.close();
  return true;
}

async function save(start: boolean) {
  if (locked.value || !ready.value || !name.value.trim()) return;
  busy.value = true;
  error.value = "";
  try {
    const id =
      props.id && !dirty.value
        ? props.id
        : await api.saveProject(props.id, name.value.trim(), instructions.value);
    await library.refresh();
    if (start) {
      const created = await chat.create(id);
      if (created) emit("created");
    }
    dialog.value?.close();
  } catch (e) {
    error.value = typeof e === "string" ? e : "Couldn’t save the project. Try again.";
  } finally {
    busy.value = false;
  }
}

async function remove() {
  if (
    !props.id ||
    locked.value ||
    !(await confirm(
      "All chats, drafts and replies will stay on this device. Chats will lose access to this project’s instructions, shared files and memories. Text already in messages stays in history.",
      "Delete project and detach chats?",
      "Delete project",
    ))
  )
    return;
  busy.value = true;
  try {
    await api.removeProject(props.id);
    await Promise.all([chat.refresh(), library.select(chat.current?.id ?? null)]);
    dialog.value?.close();
  } catch {
    error.value = "Couldn’t remove the project. Close it and try again.";
  } finally {
    busy.value = false;
  }
}

async function open(id: string) {
  if (await leave()) emit("open", id);
}
</script>

<template>
  <dialog
    ref="dialog"
    class="re-dialog library-dialog"
    aria-labelledby="project-title"
    data-testid="project-dialog"
    @cancel.prevent="leave"
    @close="emit('close')"
  >
    <header class="re-dialog__header">
      <h2 id="project-title"><Folder :size="20" /> {{ id ? "Project" : "New project" }}</h2>
      <button
        class="re-button icon"
        data-variant="ghost"
        aria-label="Close project"
        :disabled="locked"
        @click="leave"
      >
        <X :size="19" />
      </button>
    </header>
    <div class="re-dialog__body">
      <p v-if="error" role="alert">{{ error }}</p>
      <p v-else-if="!ready" role="status">Loading project…</p>
      <template v-if="ready">
        <form id="project-edit" @submit.prevent="save(!id)">
          <label>
            Project name
            <input
              class="re-input"
              v-model="name"
              aria-label="Project name"
              maxlength="120"
              required
              autofocus
              placeholder="Weekend in Budapest"
            />
          </label>
          <label>
            Instructions
            <textarea
              class="re-textarea"
              v-model="instructions"
              aria-label="Project instructions"
              rows="3"
              placeholder="How should the assistant respond in this project?"
            />
          </label>
          <p>Applies to every chat in this project. Review what’s shared before sending.</p>
        </form>
        <template v-if="id">
          <label
            >Project coding access
            <select
              class="re-input"
              data-testid="project-coding"
              :value="policy"
              :disabled="locked || !policy"
              @change="coding(($event.target as HTMLSelectElement).value)"
            >
              <option value="off">Off</option>
              <option value="inspect">Inspection only</option>
              <option value="ask">Ask before each action</option>
            </select>
          </label>
          <p>
            Applies immediately to native tools and agent launches. New chats share the selected
            checkout.
          </p>
          <CheckoutPanel :project-id="id" />
        </template>
        <template v-if="id && original">
          <h3>Shared files</h3>
          <FileShelf :project-id="id" :files="original.files" @change="load" />
          <template v-if="members.length">
            <h3>Chats · {{ members.length }}</h3>
            <div class="members">
              <button
                v-for="item in members"
                :key="item.id"
                class="re-button"
                data-variant="ghost"
                @click="open(item.id)"
              >
                <span>{{ item.preview }}</span>
                <small v-if="item.archived">Archived</small>
                <small v-else-if="item.temporary">Temporary</small>
              </button>
            </div>
          </template>
        </template>
      </template>
    </div>
    <footer class="re-dialog__footer">
      <button
        v-if="id"
        class="re-button icon delete"
        data-variant="ghost"
        aria-label="Delete project"
        title="Delete project"
        :disabled="locked || !ready"
        @click="remove"
      >
        <Trash2 :size="17" />
      </button>
      <button v-if="!id" class="re-button" data-variant="ghost" :disabled="locked" @click="leave">
        Cancel
      </button>
      <button
        class="re-button"
        form="project-edit"
        :data-variant="id ? 'secondary' : 'brand'"
        :aria-label="id ? 'Save project' : 'Create project'"
        :disabled="!ready || !dirty || !name.trim() || locked"
      >
        {{ id ? "Save project" : "Create project" }}
      </button>
      <button
        v-if="id"
        class="re-button"
        data-variant="brand"
        :disabled="!ready || !name.trim() || locked"
        aria-label="New chat in project"
        @click="save(true)"
      >
        <MessageSquarePlus :size="16" />{{ dirty ? "Save & start chat" : "New chat" }}
      </button>
    </footer>
  </dialog>
</template>

<style scoped>
h3 {
  margin: 22px 0 10px;
}
.delete {
  margin-right: auto;
}
.members {
  margin-inline: -10px;
  max-height: 144px;
  overflow-y: auto;
}
.members button {
  width: 100%;
  justify-content: space-between;
  padding-inline: 10px;
  font-weight: 450;
  font-size: 13px;
}
.members span {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
small {
  color: var(--re-color-text-muted);
}
</style>
