<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { Brain, X } from "@lucide/vue";
import { useChatStore } from "../stores/chat";
import { useLibraryStore } from "../stores/library";
import { useConfirm } from "../composables/useConfirm";
import { saveMemory } from "../api/library";
import type { Memory } from "../types/library";
import type { Turn } from "../types/chat";

const props = defineProps<{ projectId: string | null; memory?: Memory; turn?: Turn }>();
const emit = defineEmits<{ close: []; saved: [id: string] }>();
const library = useLibraryStore();
const chatId = useChatStore().current?.id ?? null;
const { confirm } = useConfirm();
const initial = props.memory?.body ?? props.turn?.text ?? "";
const body = ref(initial);
const projectId = ref(props.projectId);
const scope = computed(() =>
  projectId.value ? library.byId.get(projectId.value)?.name : "Personal",
);
const dialog = ref<HTMLDialogElement>();
const busy = ref(false);
const error = ref("");

onMounted(() => dialog.value?.showModal());

async function close() {
  if (busy.value) return;
  if (
    body.value !== initial &&
    !(await confirm("Your changes haven’t been saved.", "Discard changes?", "Discard"))
  )
    return;
  dialog.value?.close();
}

async function save() {
  if (busy.value || !body.value.trim()) return;
  busy.value = true;
  error.value = "";
  try {
    const id = await saveMemory(
      { chatId, projectId: projectId.value },
      props.memory?.id ?? null,
      body.value,
      props.turn?.runId ?? null,
    );
    await library.refresh();
    emit("saved", id);
    dialog.value?.close();
  } catch (e) {
    error.value =
      typeof e === "string" ? e : "Couldn’t save this memory. Check your storage and retry.";
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <dialog
    class="re-dialog library-dialog"
    ref="dialog"
    aria-labelledby="memory-title"
    @cancel.prevent="close"
    @close="emit('close')"
  >
    <header class="re-dialog__header">
      <h2 id="memory-title"><Brain :size="20" /> {{ memory ? "Edit memory" : "Review memory" }}</h2>
      <button class="re-button icon" data-variant="ghost" aria-label="Close memory" @click="close">
        <X :size="17" />
      </button>
    </header>
    <form id="memory-edit" class="re-dialog__body" @submit.prevent="save">
      <p v-if="error" role="alert">{{ error }}</p>
      <label
        v-if="turn && library.current?.personalEnabled && library.current.project?.memoryEnabled"
      >
        Save to
        <select class="re-input" aria-label="Memory scope" v-model="projectId">
          <option :value="library.current.project.id">{{ library.current.project.name }}</option>
          <option :value="null">Personal</option>
        </select>
      </label>
      <h3 v-else>{{ projectId ? "Project · " : "" }}{{ scope }}</h3>
      <p>
        {{
          projectId
            ? "When enabled, this memory is available only in chats in this project."
            : "When enabled, this memory is available across chats and projects."
        }}
        Temporary chats never use memory.
      </p>
      <label>
        {{ turn ? "Suggested text from " + turn.model : "Memory" }}
        <textarea
          v-model="body"
          rows="5"
          class="re-textarea"
          aria-label="Memory text"
          required
          autofocus
        />
      </label>
      <p>
        {{
          memory?.provenance ??
          (turn
            ? "Check the reply and remove anything you don’t want to remember."
            : "Added by you")
        }}
      </p>
    </form>
    <footer class="re-dialog__footer">
      <button class="re-button" data-variant="ghost" :disabled="busy" @click="close">Cancel</button>
      <button
        class="re-button"
        data-variant="brand"
        form="memory-edit"
        aria-label="Save memory"
        :disabled="busy || !body.trim()"
      >
        Save memory
      </button>
    </footer>
  </dialog>
</template>

<style scoped>
h3 + p {
  margin-top: 5px;
}
p + label {
  margin-top: 16px;
}
</style>
