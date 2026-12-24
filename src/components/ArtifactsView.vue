<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { ChevronLeft, ChevronRight, Plus, Shapes, X } from "@lucide/vue";
import { useArtifactsStore } from "../stores/artifacts";
import { useChatStore } from "../stores/chat";
import { formats, type Format } from "../types/artifact";
import ArtifactEditor from "./artifacts/ArtifactEditor.vue";
import ArtifactIcon from "./artifacts/ArtifactIcon.vue";

defineEmits<{ close: []; open: [id: string, runId: string]; revise: [] }>();
const artifacts = useArtifactsStore();
const chat = useChatStore();
const title = ref("");
const format = ref<Format>("markdown");
const initial = ref<HTMLInputElement>();
const create = ref<HTMLButtonElement>();

watch(
  () => artifacts.page,
  async (next) => {
    if (next?.view === "create") {
      title.value = next.title;
      format.value = next.format;
      await nextTick();
      initial.value?.focus();
      initial.value?.select();
    } else if (next?.view === "list") {
      await nextTick();
      create.value?.focus();
    }
  },
  { immediate: true },
);
</script>

<template>
  <section v-if="artifacts.page" class="artifacts" @drop.stop.prevent>
    <header>
      <template v-if="artifacts.page.view === 'list'">
        <Shapes class="mark" :size="18" />
        <h2>Artifacts</h2>
      </template>
      <template v-else>
        <button
          class="re-button icon"
          data-variant="ghost"
          aria-label="All artifacts in this chat"
          title="All artifacts in this chat"
          @click="artifacts.browse"
        >
          <ChevronLeft :size="17" />
        </button>
        <template v-if="artifacts.page.view === 'editor'">
          <ArtifactIcon :format="artifacts.page.editor.state.doc.format" />
          <h2 :title="artifacts.page.editor.state.doc.title">
            {{ artifacts.page.editor.state.doc.title }}
          </h2>
        </template>
        <h2 v-else>{{ artifacts.page.runId ? "Create from response" : "New artifact" }}</h2>
      </template>
      <button
        class="re-button icon"
        data-variant="ghost"
        aria-label="Close artifact panel"
        title="Close artifact panel"
        @click="$emit('close')"
      >
        <X :size="18" />
      </button>
    </header>

    <p v-if="artifacts.error" role="alert">{{ artifacts.error }}</p>
    <p v-if="artifacts.loading" role="status">Opening artifact…</p>
    <template v-else-if="artifacts.page.view === 'list'">
      <div class="actions">
        <strong>In this chat</strong>
        <button
          ref="create"
          class="re-button"
          data-size="sm"
          data-variant="brand"
          aria-label="New artifact"
          @click="artifacts.start()"
        >
          <Plus :size="15" /> New artifact
        </button>
      </div>
      <div class="list">
        <button
          v-for="artifact in artifacts.list"
          :key="artifact.id"
          class="item re-button"
          data-variant="secondary"
          data-testid="artifact-row"
          @click="artifacts.select(artifact.id)"
        >
          <ArtifactIcon :format="artifact.format" />
          <span
            >{{ artifact.title }}
            <small>{{ formats[artifact.format] }}{{ artifact.dirty ? " · Draft" : "" }}</small>
          </span>
          <ChevronRight :size="16" />
        </button>
        <div v-if="!artifacts.list.length && !artifacts.error" class="empty">
          <Shapes :size="32" />
          <h3>Start with a blank page</h3>
          <p>Create a document or use the shapes button under a response to open it here.</p>
        </div>
      </div>
    </template>
    <form
      v-else-if="artifacts.page.view === 'create'"
      class="library-dialog"
      @submit.prevent="artifacts.create(title.trim(), format)"
    >
      <label
        >Title
        <input
          ref="initial"
          v-model="title"
          class="re-input"
          placeholder="Untitled artifact"
          aria-label="New artifact title"
          maxlength="100"
          required
        />
      </label>
      <label
        >Format
        <select v-model="format" class="re-input" aria-label="Artifact format">
          <option v-for="(label, value) in formats" :key="value" :value="value">{{ label }}</option>
        </select>
      </label>
      <div class="summary">
        <ArtifactIcon :format="format" />
        <p v-if="artifacts.page.runId">
          {{
            format === "markdown"
              ? "Start with the response."
              : "Use the first code block, or the whole response if there isn’t one."
          }}
          The first version links back to the original message.
        </p>
        <p v-else>
          Start a blank {{ formats[format] }} artifact. Your drafts and saved versions stay with
          this chat.
        </p>
      </div>
      <button
        class="re-button"
        aria-label="Create artifact"
        data-variant="brand"
        :disabled="!title.trim() || (!chat.current && chat.busy)"
      >
        Create artifact
      </button>
    </form>
    <ArtifactEditor
      v-else
      :key="artifacts.page.editor.state.doc.id + (artifacts.page.pin ?? '')"
      :editor="artifacts.page.editor"
      :pin="artifacts.page.pin"
      @open="(id, runId) => $emit('open', id, runId)"
      @revise="$emit('revise')"
    />
  </section>
</template>

<style scoped>
.artifacts {
  height: 100%;
  display: flex;
  flex-direction: column;
  padding: 0 16px 16px;
  font-size: 13px;
  overflow: hidden auto;
  container-type: inline-size;
}
header,
.actions,
.summary {
  display: flex;
  align-items: center;
  gap: 9px;
}
header {
  flex: none;
  min-height: 62px;
  margin-inline: -6px;
  gap: 6px;
}
.mark {
  margin-inline: 6px 3px;
  color: var(--accent);
}
h2 {
  font-size: 15px;
  font-weight: 620;
  letter-spacing: -0.02em;
  margin-right: auto;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.actions {
  margin-top: 10px;
  justify-content: space-between;
  color: var(--re-color-text-muted);
}
.item {
  display: flex;
  width: 100%;
  margin-top: 10px;
  padding: 12px 14px;
  height: auto;
  text-align: left;
  gap: 12px;
  border-radius: 13px;
  background: var(--re-color-bg);
}
.item span {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.item small {
  display: block;
  font-size: 12px;
  margin-top: 3px;
  font-weight: 420;
}
.item small,
.item svg:last-child,
.empty p,
[role="status"] {
  color: var(--re-color-text-muted);
}
.empty {
  text-align: center;
  max-width: 258px;
  margin: 19vh auto 0;
}
.empty svg {
  color: var(--accent);
}
h3 {
  font:
    480 24px/1.3 "Newsreader Variable",
    Georgia,
    serif;
  margin: 10px auto 4px;
}
form.library-dialog {
  margin: 12px auto;
  width: 100%;
  max-height: none;
  padding: 18px;
  border: 1px solid var(--re-color-border);
}
.summary {
  padding: 20px 0 24px;
  align-items: flex-start;
}
form button {
  width: 100%;
}
[role="alert"] {
  margin-bottom: 10px;
  color: var(--re-color-danger-text);
  overflow-wrap: anywhere;
}
</style>
