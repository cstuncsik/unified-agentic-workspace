<script setup lang="ts">
import { computed, ref } from "vue";
import { Brain, Folder, MessageCircleDashed, Pencil, Plus, Trash2 } from "@lucide/vue";
import { useChatStore } from "../stores/chat";
import { useLibraryStore } from "../stores/library";
import { useConfirm } from "../composables/useConfirm";
import { setMemory, removeMemory } from "../api/library";
import type { Memory } from "../types/library";
import MemoryDialog from "./MemoryDialog.vue";

const chat = useChatStore();
const library = useLibraryStore();
const { confirm } = useConfirm();
const editing = ref<{ projectId: string | null; memory?: Memory }>();
const error = ref("");
const busy = ref(false);

const groups = computed(() => {
  const data = library.current;
  if (!data) return [];
  const group = (projectId: string | null, enabled: boolean, description: string) => ({
    projectId,
    enabled,
    description,
    title: projectId ? "Project memory" : "Personal memory",
    label: projectId ? "project memory" : "personal memory",
    entries: data.memories.filter((m) => m.projectId === projectId),
  });
  const result = [group(null, data.personalEnabled, "Across all your chats and projects")];
  const project = data.project;
  if (project) result.push(group(project.id, project.memoryEnabled, "Only in " + project.name));
  return result;
});

function toggle(event: Event, projectId: string | null, enabled: boolean) {
  // Native checkboxes update before change. Keep showing the saved state
  // until the engine confirms a change, especially a request to disable.
  (event.currentTarget as HTMLInputElement).checked = enabled;
  void change(projectId, !enabled);
}

async function change(projectId: string | null, action: boolean | Memory) {
  if (busy.value) return;
  const scope = { chatId: chat.current?.id ?? null, projectId };
  if (
    typeof action !== "boolean" &&
    !(await confirm(
      "Future requests won’t use this memory. Text already in your chat history will stay there.",
      "Delete memory?",
    ))
  )
    return;
  busy.value = true;
  error.value = "";
  try {
    if (typeof action === "boolean") await setMemory(scope, action);
    else await removeMemory(scope, action.id);
    await library.refresh();
  } catch {
    error.value = "Couldn’t update memory. Check your storage and try again.";
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div data-testid="memory-view">
    <div v-if="chat.summary?.temporary" class="empty">
      <MessageCircleDashed :size="24" />
      <h3>Memory is off for temporary chats.</h3>
      <p>
        This chat is saved locally. It can’t read personal or project memories or create new ones.
      </p>
    </div>
    <template v-else>
      <p>
        Only memories you save are available for future requests. Review them before sharing.
        Temporary chats skip memory.
      </p>
      <p v-if="error || library.error" role="alert">{{ error || library.error }}</p>
      <section v-for="group in groups" :key="group.projectId ?? 'personal'">
        <label>
          <component :is="group.projectId ? Folder : Brain" :size="17" />
          {{ group.title }}
          <input
            type="checkbox"
            :checked="group.enabled"
            :disabled="busy"
            :aria-label="group.title"
            @change="toggle($event, group.projectId, group.enabled)"
          />
        </label>
        <p>{{ group.enabled ? group.description : "Off · Saved entries stay on this device" }}</p>
        <div v-for="entry in group.entries" :key="entry.id" class="entry">
          <div>{{ entry.body }}</div>
          <footer>
            <span>{{ entry.provenance }}</span>
            <button
              class="re-button icon"
              data-variant="ghost"
              :aria-label="'Edit ' + group.label"
              title="Edit memory"
              @click="editing = { projectId: group.projectId, memory: entry }"
            >
              <Pencil :size="14" />
            </button>
            <button
              class="re-button icon"
              data-variant="ghost"
              :aria-label="'Delete ' + group.label"
              title="Delete memory"
              :disabled="busy"
              @click="change(group.projectId, entry)"
            >
              <Trash2 :size="14" />
            </button>
          </footer>
        </div>
        <button
          v-if="group.enabled"
          class="re-button add"
          data-variant="ghost"
          :aria-label="'Add ' + group.label"
          @click="editing = { projectId: group.projectId }"
        >
          <Plus :size="15" /> Add memory
        </button>
      </section>
      <p v-if="!library.current?.project">Open a chat in a project to manage its memories.</p>
      <MemoryDialog v-if="editing" v-bind="editing" @close="editing = undefined" />
    </template>
  </div>
</template>

<style scoped>
section {
  border-top: 1px solid var(--re-color-border);
  margin-block: 18px;
  padding-top: 18px;
  overflow-wrap: anywhere;
}
h3,
label {
  font-size: 14px;
  font-weight: 590;
}
label,
footer {
  display: flex;
  align-items: center;
  gap: 7px;
}
label {
  cursor: pointer;
}
label svg,
.empty svg {
  color: var(--accent);
}
input {
  margin-left: auto;
  width: 17px;
  height: 17px;
  accent-color: var(--re-color-accent-600);
}
p {
  margin-top: 6px;
  line-height: 1.55;
  font-size: 13px;
  color: var(--re-color-text-muted);
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
.entry {
  padding: 12px 12px 6px;
  margin-top: 12px;
  background: var(--re-color-bg);
  border-radius: 11px;
  border: 1px solid var(--re-color-border);
}
.entry > div {
  white-space: pre-wrap;
  line-height: 1.55;
}
footer {
  margin: 4px -5px 0 0;
  gap: 2px;
}
footer span {
  margin-right: auto;
  color: var(--re-color-text-muted);
  font-size: 11px;
}
.icon {
  height: 25px;
  width: 25px;
}
.add {
  color: var(--accent);
  margin: 7px 0 0 -7px;
  height: 30px;
  padding-inline: 7px;
  font-size: 13px;
}
.empty {
  margin-top: 36px;
  text-align: center;
}
.empty h3 {
  margin-top: 12px;
}
</style>
