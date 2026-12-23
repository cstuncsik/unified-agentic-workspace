<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import {
  GitBranch,
  Folder,
  PanelLeft,
  PanelRight,
  SquarePen,
  MessageCircleDashed,
} from "@lucide/vue";
import { useChatStore } from "./stores/chat";
import { useLibraryStore } from "./stores/library";
import ProjectDialog from "./components/ProjectDialog.vue";
import { storeToRefs } from "pinia";
import DestinationReview from "./components/DestinationReview.vue";
import ChatSidebar from "./components/ChatSidebar.vue";
import ChatPath from "./components/ChatPath.vue";
import ChatComposer from "./components/ChatComposer.vue";
import ChatDetails from "./components/ChatDetails.vue";
import PaneDivider from "./components/PaneDivider.vue";
import ConfirmDialog from "./components/ConfirmDialog.vue";
import SettingsView from "./components/SettingsView.vue";
import { useConfirm } from "./composables/useConfirm";
import { hint, shortcutFor } from "./shortcuts";

const ChatTranscript = defineAsyncComponent(() => import("./components/ChatTranscript.vue"));
import { useCheckouts } from "./stores/checkouts";
const checkouts = useCheckouts();
const chat = useChatStore();
watch(
  [() => chat.current?.id, () => chat.summary?.checkoutId],
  ([id, checkout]) => checkouts.select(checkout && id ? id : null),
  { immediate: true },
);
watch(
  () => chat.active,
  (active, previous) => {
    if (!active && previous && checkouts.active) void checkouts.refresh();
  },
);
const library = useLibraryStore();
const { draft } = storeToRefs(chat);
const providerSettings = ref(false);
const toolSettings = ref(false);
const settingsOpen = ref(false);
const detailsOpen = ref(false);
const screenWidth = ref(window.innerWidth);
const compact = computed(() => screenWidth.value < 760);
const fitsBothPanes = computed(() => screenWidth.value >= 1060);
const sidebarOpen = ref(!compact.value);
const sidebarWidth = ref(268);
const detailsWidth = ref(332);
const sidebarDrawer = computed(() => compact.value && sidebarOpen.value);
const detailsDrawer = computed(
  () => detailsOpen.value && (sidebarOpen.value ? !fitsBothPanes.value : compact.value),
);
const composer = ref<InstanceType<typeof ChatComposer>>();
const details = ref<InstanceType<typeof ChatDetails>>();
const sidebar = ref<HTMLElement>();
const history = ref<InstanceType<typeof ChatSidebar>>();
const match = ref<string>();
const detailsButton = ref<HTMLButtonElement>();
const expandButton = ref<HTMLButtonElement>();
const { confirm, open: confirming } = useConfirm();

function resize() {
  screenWidth.value = window.innerWidth;
}
watch(
  () => chat.pending,
  (pending) => {
    if (!pending) composer.value?.focus();
  },
  { flush: "post" },
);
// Transcript actions can also navigate, without opening the sidebar.
watch(
  () => chat.current?.id,
  (id, previous) => {
    if (id && previous && !sidebarDrawer.value) composer.value?.focus();
  },
  { flush: "post" },
);
watch(compact, (small) => {
  sidebarOpen.value = !small;
});

async function toggleSidebar() {
  if (!fitsBothPanes.value) detailsOpen.value = false;
  sidebarOpen.value = !sidebarOpen.value;
  await nextTick();
  if (sidebarOpen.value) sidebar.value?.querySelector("button")?.focus();
  else expandButton.value?.focus();
}

async function openGit() {
  if (!chat.current && !(await chat.create(null, false, true))) return;
  if (sidebarDrawer.value) sidebarOpen.value = false;
  detailsOpen.value = true;
  await nextTick();
  details.value?.git();
}

async function toggleDetails() {
  if (sidebarDrawer.value) sidebarOpen.value = false;
  detailsOpen.value = !detailsOpen.value;
  await nextTick();
  if (detailsOpen.value) details.value?.focus();
  else detailsButton.value?.focus();
}

function openSettings(providers = false, tools = false) {
  providerSettings.value = providers;
  toolSettings.value = tools;
  settingsOpen.value = true;
}

async function afterNavigation(runId?: string) {
  if (sidebarDrawer.value) sidebarOpen.value = false;
  if (detailsDrawer.value) detailsOpen.value = false;
  await nextTick();
  if (runId) match.value = runId;
  else composer.value?.focus();
}

async function navigate(id?: string, runId?: string) {
  if (!id && !chat.current && draft.value) {
    if (
      !(await confirm("This removes the unsent message in New chat.", "Discard draft?", "Discard"))
    )
      return;
    draft.value = "";
  }
  match.value = undefined;
  await chat.open(id, runId);
  await afterNavigation(runId);
}

function drop(event: DragEvent) {
  if (event.target instanceof Element && event.target.closest("dialog")) return;
  if (event.dataTransfer?.files.length) composer.value?.transfer(event);
}

async function temporary() {
  if (await chat.create(null, true)) await afterNavigation();
}

async function search() {
  if (detailsDrawer.value) detailsOpen.value = false;
  if (!sidebarOpen.value) await toggleSidebar();
  history.value?.focusSearch();
}

const actions = {
  newChat: navigate,
  search,
  sidebar: toggleSidebar,
  context: toggleDetails,
  settings: openSettings,
};
function handleKey(event: KeyboardEvent) {
  if (
    chat.pending ||
    library.projectSheet !== undefined ||
    (event.target instanceof Element && event.target.closest("dialog[open]")) ||
    event.defaultPrevented ||
    event.isComposing ||
    confirming.value ||
    settingsOpen.value
  )
    return;
  if (event.key === "Escape") {
    if (detailsOpen.value) void toggleDetails();
    else if (sidebarDrawer.value) void toggleSidebar();
    else if (chat.editing && !chat.busy) chat.cancelEdit();
    return;
  }
  const shortcut = shortcutFor(event);
  if (shortcut) {
    event.preventDefault();
    if (!event.repeat) void actions[shortcut]();
  }
}
onMounted(() => {
  void chat.initialize();
  window.addEventListener("resize", resize);
  window.addEventListener("keydown", handleKey);
});
onUnmounted(() => {
  window.removeEventListener("resize", resize);
  window.removeEventListener("keydown", handleKey);
});
</script>

<template>
  <div class="shell" @dragover.prevent @drop.prevent>
    <aside
      v-if="sidebarOpen"
      id="sidebar"
      ref="sidebar"
      aria-label="Sidebar"
      class="sidebar"
      :class="{ drawer: sidebarDrawer }"
      :inert="detailsDrawer || undefined"
      :style="{ width: sidebarWidth + 'px' }"
    >
      <ChatSidebar
        ref="history"
        @collapse="toggleSidebar"
        @settings="openSettings"
        @new-chat="navigate()"
        @temporary="temporary"
        @open="navigate"
        @created="afterNavigation()"
      />
      <PaneDivider
        v-if="!sidebarDrawer"
        v-model="sidebarWidth"
        side="left"
        :min="205"
        :max="320"
        label="Sidebar width"
      />
    </aside>
    <main :inert="sidebarDrawer || detailsDrawer || undefined">
      <header>
        <template v-if="!sidebarOpen">
          <button
            ref="expandButton"
            class="re-button icon"
            data-variant="ghost"
            aria-label="Expand sidebar"
            :title="`Expand sidebar (${hint('sidebar')})`"
            @click="toggleSidebar"
          >
            <PanelLeft :size="18" />
          </button>
          <button
            class="re-button icon"
            data-variant="ghost"
            aria-label="New chat"
            :title="`New chat (${hint('newChat')})`"
            @click="navigate()"
          >
            <SquarePen :size="18" />
          </button>
        </template>
        <button
          v-if="library.current?.project"
          class="re-button project"
          data-variant="ghost"
          aria-label="Project settings"
          :title="library.current.project.name"
          @click="library.projectSheet = library.current.project.id"
        >
          <Folder :size="16" /><span>{{ library.current.project.name }}</span>
        </button>
        <span
          v-if="chat.summary?.temporary"
          class="temporary"
          title="History is saved locally. Memory is off."
        >
          <MessageCircleDashed :size="16" /> Temporary
        </span>
        <ChatPath v-if="chat.current" :path="chat.path" @open="navigate" />
        <button
          v-if="!chat.summary?.temporary"
          class="re-button git"
          data-variant="ghost"
          aria-label="Open Git and agents"
          :disabled="chat.busy && !chat.current"
          :title="checkouts.active?.path ?? 'Attach a repository or use an installed coding agent'"
          @click="openGit"
        >
          <GitBranch :size="16" /><span>{{
            checkouts.active ? (checkouts.active.branch ?? "Detached") : "Git"
          }}</span>
        </button>
        <button
          v-if="!detailsOpen"
          ref="detailsButton"
          class="re-button icon"
          data-variant="ghost"
          aria-label="Open chat details"
          :title="`Chat details (${hint('context')})`"
          @click="toggleDetails"
        >
          <PanelRight :size="19" />
        </button>
      </header>
      <div class="conversation" :class="{ started: chat.current }" @drop.prevent="drop">
        <ChatTranscript
          v-if="chat.current"
          :conversation="chat.current"
          :match="match"
          @open="navigate"
        />
        <ChatComposer
          ref="composer"
          v-model="draft"
          @providers="openSettings(true)"
          @tools="openSettings(false, true)"
        />
      </div>
    </main>
    <div
      v-if="sidebarDrawer || detailsDrawer"
      class="backdrop"
      aria-hidden="true"
      @click="sidebarDrawer ? toggleSidebar() : toggleDetails()"
    />
    <aside
      v-if="detailsOpen"
      aria-label="Chat details"
      class="context"
      :class="{ drawer: detailsDrawer }"
      :style="{ width: detailsWidth + 'px' }"
    >
      <PaneDivider
        v-if="!detailsDrawer"
        v-model="detailsWidth"
        side="right"
        :min="240"
        :max="400"
        label="Chat details width"
      />
      <ChatDetails
        ref="details"
        :draft="draft"
        :usage="chat.current?.usage"
        @close="toggleDetails"
      />
    </aside>
    <ProjectDialog
      v-if="library.projectSheet !== undefined"
      :id="library.projectSheet"
      @close="library.projectSheet = undefined"
      @open="navigate"
      @created="afterNavigation()"
    />
    <DestinationReview
      v-if="chat.pending"
      :review="chat.pending.review"
      :fresh="chat.pending.input.fresh"
      @cancel="chat.pending = null"
      @approve="chat.approve"
    />
    <SettingsView
      v-if="settingsOpen"
      :providers="providerSettings"
      :tools="toolSettings"
      @close="settingsOpen = false"
    />
    <ConfirmDialog />
  </div>
</template>

<style scoped>
.shell {
  display: flex;
  height: 100%;
  overflow: hidden;
}
aside {
  position: relative;
  flex: none;
  background: var(--re-color-bg-subtle);
  max-width: 88vw;
}
.sidebar {
  border-right: 1px solid var(--re-color-border);
  left: 0;
}
.context {
  border-left: 1px solid var(--re-color-border);
  right: 0;
}
.drawer {
  position: absolute;
  inset-block: 0;
  z-index: 3;
}
.backdrop {
  position: absolute;
  inset: 0;
  background: #08091455;
  z-index: 2;
}
main {
  flex: 1;
  min-width: 0;
  container-type: inline-size;
  display: flex;
  flex-direction: column;
}
header {
  display: flex;
  align-items: center;
  height: 62px;
  flex-shrink: 0;
  padding: 0 16px;
  gap: 2px;
}
.project,
.temporary {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--accent);
  font-size: 13px;
}
.project {
  max-width: 30%;
  min-width: 0;
  padding-inline: 7px;
}
.project span {
  overflow: hidden;
  text-overflow: ellipsis;
}
.temporary {
  margin-inline: 5px;
  flex: none;
}
@container (width < 510px) {
  .project {
    max-width: 25%;
  }
  .project:has(+ .temporary) {
    max-width: 23%;
  }
  .temporary {
    font-size: 12px;
    gap: 4px;
  }
}
header .git {
  margin-left: auto;
  font-size: 12px;
  min-width: 32px;
  max-width: min(30%, 215px);
  padding: 6px 9px;
  color: var(--re-color-text-muted);
}
.git span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
@container (width < 500px) {
  .git span {
    display: none;
  }
}
header .temporary ~ [aria-label="Open chat details"] {
  margin-left: auto;
}
.conversation {
  flex: 1;
  display: flex;
  flex-direction: column;
  padding-inline: clamp(16px, 4cqi, 48px);
  overflow: hidden auto;
  container-type: inline-size;
}
.conversation.started {
  min-height: 0;
}
</style>
