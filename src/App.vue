<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import {
  GitBranch,
  Folder,
  PanelLeft,
  PanelRight,
  SquarePen,
  MessageCircleDashed,
  PanelsTopLeft,
  Maximize2,
  MessageSquareText,
} from "@lucide/vue";
import { useChatStore } from "./stores/chat";
import { useArtifactsStore } from "./stores/artifacts";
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
import UpdateBanner from "./components/UpdateBanner.vue";
import { useUpdater } from "./composables/useUpdater";
import SettingsView from "./components/SettingsView.vue";
import { useConfirm } from "./composables/useConfirm";
import { useQuickChat } from "./composables/useQuickChat";
import { hint, shortcutFor } from "./shortcuts";

const ChatTranscript = defineAsyncComponent(() => import("./components/ChatTranscript.vue"));
const ArtifactsView = defineAsyncComponent(() => import("./components/ArtifactsView.vue"));
const AutomationsView = defineAsyncComponent(() => import("./components/AutomationsView.vue"));
import { useCheckouts } from "./stores/checkouts";
const checkouts = useCheckouts();
const chat = useChatStore();
const artifacts = useArtifactsStore();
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
const voiceSettings = ref(false);
const settingsOpen = ref(false);
const updates = useUpdater();
const updateSettings = ref(false);
const automationsOpen = ref(false);
const detailsOpen = ref(false);
const { quick, resizing, showQuickChat } = useQuickChat(
  () => composer.value?.focus(),
  (message) => (chat.error = message),
);
const screenWidth = ref(window.innerWidth);
const compact = computed(() => screenWidth.value < 760);
const fitsBothPanes = computed(() => screenWidth.value >= 1060);
const sidebarOpen = ref(!compact.value);
const sidebarWidth = ref(268);
const detailsWidth = ref(332);
const artifactWidth = ref(490);
const panelOpen = computed(() => detailsOpen.value || !!artifacts.page);
const sidebarDrawer = computed(() => !quick.value && compact.value && sidebarOpen.value);
const detailsDrawer = computed(
  () =>
    !quick.value && panelOpen.value && (sidebarOpen.value ? !fitsBothPanes.value : compact.value),
);
const artifactMax = computed(() =>
  detailsDrawer.value
    ? screenWidth.value
    : Math.max(340, screenWidth.value - (sidebarOpen.value ? sidebarWidth.value : 0) - 360),
);
watch(
  () => artifacts.page,
  (page) => {
    if (!page) return;
    if (quick.value) void showQuickChat(false);
    if (sidebarDrawer.value) sidebarOpen.value = false;
    detailsOpen.value = false;
  },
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
  if (!quick.value && !resizing.value) sidebarOpen.value = !small;
});

async function toggleSidebar() {
  if (!fitsBothPanes.value) {
    detailsOpen.value = false;
    artifacts.close();
  }
  sidebarOpen.value = !sidebarOpen.value;
  await nextTick();
  if (sidebarOpen.value) sidebar.value?.querySelector("button")?.focus();
  else expandButton.value?.focus();
}

async function openGit() {
  if (!chat.current && !(await chat.create(null, false, true))) return;
  if (sidebarDrawer.value) sidebarOpen.value = false;
  artifacts.close();
  detailsOpen.value = true;
  await nextTick();
  details.value?.git();
}

async function toggleDetails() {
  if (sidebarDrawer.value) sidebarOpen.value = false;
  artifacts.close();
  detailsOpen.value = !detailsOpen.value;
  await nextTick();
  if (detailsOpen.value) details.value?.focus();
  else detailsButton.value?.focus();
}

function closePanel() {
  if (artifacts.page) {
    artifacts.close();
    void nextTick(() => composer.value?.focus());
  } else if (detailsOpen.value) void toggleDetails();
}

function revise() {
  if (detailsDrawer.value) artifacts.close();
  void nextTick(() => composer.value?.focus());
}

function openSettings(providers = false, tools = false, voice = false, review = false) {
  updateSettings.value = review;
  providerSettings.value = providers;
  toolSettings.value = tools;
  voiceSettings.value = voice;
  settingsOpen.value = true;
}

async function afterNavigation(runId?: string) {
  if (sidebarDrawer.value) sidebarOpen.value = false;
  if (detailsDrawer.value) closePanel();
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
  if (detailsDrawer.value) closePanel();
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
    settingsOpen.value ||
    automationsOpen.value
  )
    return;
  if (event.key === "Escape") {
    if (quick.value) void showQuickChat(false);
    else if (panelOpen.value) closePanel();
    else if (sidebarDrawer.value) void toggleSidebar();
    else if (chat.editing && !chat.busy) chat.cancelEdit();
    return;
  }
  const shortcut = shortcutFor(event);
  if (shortcut) {
    event.preventDefault();
    if (!event.repeat) {
      if (quick.value && ["sidebar", "search", "context"].includes(shortcut)) {
        void showQuickChat(false).then(() => actions[shortcut]());
      } else void actions[shortcut]();
    }
  }
}
onMounted(() => {
  void chat.initialize();
  void updates.startup();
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
      v-show="!quick"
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
        @automations="automationsOpen = true"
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
      <header v-if="quick" class="quick">
        <MessageSquareText :size="17" /><strong>Quick chat</strong>
        <ChatPath v-if="chat.current" :path="chat.path" @open="navigate" />
        <button
          class="re-button"
          data-variant="secondary"
          :disabled="resizing"
          @click="showQuickChat(false)"
        >
          <Maximize2 :size="15" /> Open in main window
        </button>
      </header>
      <header v-else>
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
          class="re-button icon"
          data-variant="ghost"
          aria-label="Open quick chat"
          title="Open quick chat"
          :disabled="resizing"
          @click="showQuickChat(true)"
        >
          <PanelsTopLeft :size="17" />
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
      <UpdateBanner v-if="!quick" @review="openSettings(false, false, false, true)" />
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
          @voice="openSettings(false, false, true)"
        />
      </div>
    </main>
    <div
      v-if="sidebarDrawer || detailsDrawer"
      class="backdrop"
      aria-hidden="true"
      @click="sidebarDrawer ? toggleSidebar() : closePanel()"
    />
    <aside
      v-if="panelOpen"
      v-show="!quick"
      :aria-label="artifacts.page ? 'Artifact panel' : 'Chat details'"
      class="context"
      :class="{ drawer: detailsDrawer }"
      :style="{
        width: (artifacts.page ? Math.min(artifactWidth, artifactMax) : detailsWidth) + 'px',
      }"
    >
      <template v-if="artifacts.page">
        <PaneDivider
          v-if="!detailsDrawer"
          :model-value="Math.min(artifactWidth, artifactMax)"
          side="right"
          :min="340"
          :max="artifactMax"
          label="Artifact panel width"
          @update:model-value="artifactWidth = $event"
        />
        <ArtifactsView @close="closePanel" @open="navigate" @revise="revise" />
      </template>
      <template v-else>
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
      </template>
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
    <AutomationsView v-if="automationsOpen" @close="automationsOpen = false" @open="navigate" />
    <SettingsView
      v-if="settingsOpen"
      :providers="providerSettings"
      :tools="toolSettings"
      :voice="voiceSettings"
      :updates="updateSettings"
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
/* WebKitGTK can paint overlay scrollbars through the drawer and review
   dialog. Leave the transcript in place while its controls are inert. */
main[inert] :deep(:is(pre, [aria-label="Conversation"])),
.shell:has(> dialog[open]) main :deep(:is(pre, [aria-label="Conversation"])),
.shell:has(> dialog[open]) .context :deep(textarea) {
  overflow: hidden;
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
.quick {
  gap: 7px;
  color: var(--accent);
  font-size: 13px;
  border-bottom: 1px solid var(--re-color-border);
}
.quick strong,
.quick button {
  flex: none;
}
.quick button {
  margin-left: auto;
  padding-inline: 11px;
  gap: 7px;
  font-size: 13px;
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
header .temporary ~ [aria-label="Open quick chat"] {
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
