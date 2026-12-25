<script setup lang="ts">
import { computed, nextTick, onMounted, ref } from "vue";
import {
  Archive,
  ArchiveRestore,
  CornerDownRight,
  FolderInput,
  Pencil,
  Star,
  StarOff,
  Trash2,
} from "@lucide/vue";
import { useLibraryStore } from "../stores/library";
import { useChatStore } from "../stores/chat";
import type { ChatChange, RecentChat } from "../types/chat";
import { useConfirm } from "../composables/useConfirm";

const props = defineProps<{ item: RecentChat; anchor: DOMRect; openedByPointer: boolean }>();
const emit = defineEmits<{ close: []; child: [id: string] }>();
const chat = useChatStore();
const library = useLibraryStore();
const moving = ref(false);
const project = ref(props.item.projectId ?? "");
const { confirm } = useConfirm();
const dialog = ref<HTMLDialogElement>();
const title = ref(props.item.preview);
const input = ref<HTMLInputElement>();
const renaming = ref(false);
const running = computed(() => ["pending", "streaming"].includes(props.item.status ?? ""));

onMounted(() => {
  const el = dialog.value!;
  el.showModal();
  const { bottom, left, top } = props.anchor;
  const gap = 8;
  const below = bottom + gap;
  const above = Math.max(gap, top - el.offsetHeight - gap);
  const y = below + el.offsetHeight <= window.innerHeight - gap ? below : above;
  el.style.setProperty("--x", Math.min(left, window.innerWidth - el.offsetWidth - gap) + "px");
  el.style.setProperty("--y", y + "px");
});

function move(delta: number) {
  const buttons = Array.from(dialog.value!.querySelectorAll<HTMLButtonElement>("button:enabled"));
  const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
  if (current < 0) {
    buttons[delta > 0 ? 0 : buttons.length - 1]?.focus();
    return;
  }
  buttons[(current + delta + buttons.length) % buttons.length]?.focus();
}

async function rename() {
  renaming.value = true;
  await nextTick();
  input.value?.focus();
  input.value?.select();
}

async function moveToProject() {
  moving.value = true;
  await nextTick();
  dialog.value?.querySelector("select")?.focus();
}

async function applyMove() {
  dialog.value?.close();
  await chat.move(props.item.id, project.value || null);
}

function child() {
  dialog.value?.close();
  emit("child", props.item.id);
}

async function change(action: ChatChange) {
  const { id, preview } = props.item;
  dialog.value?.close();
  if (
    action.kind === "delete" &&
    !(await confirm(
      "This permanently removes the chat, its messages, variants, artifacts and drafts. Child chats become separate chats. Copies in forks include referenced attachments and artifact versions.",
      `Delete “${preview}”?`,
    ))
  )
    return;
  await chat.update(id, action);
}
</script>

<template>
  <dialog
    ref="dialog"
    :class="renaming || moving ? 're-dialog' : 'menu'"
    :aria-label="moving ? 'Move to project' : renaming ? 'Rename chat' : 'Chat actions'"
    @close="emit('close')"
    @click.self="dialog?.close()"
  >
    <form v-if="moving" @submit.prevent="applyMove">
      <div class="re-dialog__body">
        <label
          >Move this chat to
          <select v-model="project" aria-label="Chat project" class="re-input">
            <option value="">No project</option>
            <option v-for="p in library.projects" :key="p.id" :value="p.id">{{ p.name }}</option>
          </select>
        </label>
        <p>
          Only this chat moves. Future messages use the new project’s context. Earlier messages,
          one-chat files, artifacts and drafts stay with this chat.
        </p>
      </div>
      <div class="re-dialog__footer">
        <button type="button" class="re-button" data-variant="ghost" @click="dialog?.close()">
          Cancel
        </button>
        <button
          class="re-button"
          data-variant="brand"
          aria-label="Move chat"
          :disabled="project === (item.projectId ?? '')"
        >
          Move chat
        </button>
      </div>
    </form>
    <form v-else-if="renaming" @submit.prevent="change({ kind: 'rename', title })">
      <label class="re-dialog__body"
        >Chat title
        <input
          ref="input"
          class="re-input"
          v-model="title"
          maxlength="120"
          aria-label="Chat title"
          required
        />
      </label>
      <div class="re-dialog__footer">
        <button type="button" class="re-button" data-variant="ghost" @click="dialog?.close()">
          Cancel
        </button>
        <button class="re-button" data-variant="brand" :disabled="!title.trim()">Rename</button>
      </div>
    </form>
    <div
      v-else
      class="re-menu__panel"
      :tabindex="openedByPointer ? -1 : undefined"
      :autofocus="openedByPointer || undefined"
      @keydown.down.prevent="move(1)"
      @keydown.up.prevent="move(-1)"
    >
      <button class="re-menu__item" @click="child">
        <CornerDownRight :size="16" /> New child chat
      </button>
      <button class="re-menu__item" @click="rename"><Pencil :size="16" /> Rename</button>
      <button
        v-if="library.projects.length"
        class="re-menu__item"
        aria-label="Move to project"
        @click="moveToProject"
      >
        <FolderInput :size="16" /> Move to project
      </button>
      <button class="re-menu__item" @click="change({ kind: 'star', value: !item.starred })">
        <component :is="item.starred ? StarOff : Star" :size="16" />
        {{ item.starred ? "Unstar" : "Star" }}
      </button>
      <button class="re-menu__item" @click="change({ kind: 'archive', value: !item.archived })">
        <component :is="item.archived ? ArchiveRestore : Archive" :size="16" />
        {{ item.archived ? "Restore" : "Archive" }}
      </button>
      <div class="re-menu__separator"></div>
      <button
        class="re-menu__item delete"
        :disabled="running"
        :title="running ? 'Stop the response before deleting' : undefined"
        @click="change({ kind: 'delete' })"
      >
        <Trash2 :size="16" /> Delete
      </button>
    </div>
  </dialog>
</template>

<style scoped>
.menu {
  position: fixed;
  inset: var(--y, 0) auto auto var(--x, 0);
  margin: 0;
  padding: 0;
  border: 0;
  border-radius: 13px;
  box-shadow: 0 5px 24px #08091424;
}
.menu::backdrop {
  background: transparent;
}
.re-menu__panel {
  position: static;
  box-shadow: none;
  border-color: var(--re-color-border-strong);
  border-radius: inherit;
  padding: 5px;
  background: var(--re-color-bg);
}
/* A pointer-opened menu receives focus without preselecting a command. */
.re-menu__panel:focus {
  outline: none;
}
.re-menu__item {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 13px;
  border-radius: 8px;
  padding: 9px 11px;
}
.re-menu__item:focus-visible {
  outline-offset: -2px;
  box-shadow: none;
}
.delete:enabled {
  color: var(--re-color-danger-text);
}
.re-dialog {
  width: min(92vw, 420px);
  margin: auto;
  border-radius: 16px;
  background: var(--re-color-bg);
}
.re-dialog__body {
  display: grid;
  gap: 8px;
  font-weight: 600;
}
input,
select,
p {
  font-weight: 400;
}
p {
  color: var(--re-color-text-muted);
  font-size: 13px;
}
select {
  appearance: auto;
  cursor: pointer;
  display: block;
  margin-top: 8px;
  width: 100%;
}
</style>
