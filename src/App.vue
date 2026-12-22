<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { PanelLeft, PanelRight, SquarePen } from "@lucide/vue";
import ChatSidebar from "./components/ChatSidebar.vue";
import ChatComposer from "./components/ChatComposer.vue";
import ChatDetails from "./components/ChatDetails.vue";
import PaneDivider from "./components/PaneDivider.vue";
import ConfirmDialog from "./components/ConfirmDialog.vue";
import SettingsView from "./components/SettingsView.vue";
import { useConfirm } from "./composables/useConfirm";
import { hint, shortcutFor } from "./shortcuts";

const draft = ref("");
const settingsOpen = ref(false);
const detailsOpen = ref(false);
const screenWidth = ref(window.innerWidth);
const compact = computed(() => screenWidth.value < 760);
const fitsBothPanes = computed(() => screenWidth.value >= 1060);
const sidebarOpen = ref(!compact.value);
const sidebarWidth = ref(242);
const detailsWidth = ref(280);
const sidebarDrawer = computed(() => compact.value && sidebarOpen.value);
const detailsDrawer = computed(
  () => detailsOpen.value && (sidebarOpen.value ? !fitsBothPanes.value : compact.value),
);
const composer = ref<InstanceType<typeof ChatComposer>>();
const details = ref<InstanceType<typeof ChatDetails>>();
const sidebar = ref<HTMLElement>();
const detailsButton = ref<HTMLButtonElement>();
const expandButton = ref<HTMLButtonElement>();
const { confirm, open: confirming } = useConfirm();

function resize() {
  screenWidth.value = window.innerWidth;
}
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

async function toggleDetails() {
  if (sidebarDrawer.value) sidebarOpen.value = false;
  detailsOpen.value = !detailsOpen.value;
  await nextTick();
  if (detailsOpen.value) details.value?.focus();
  else detailsButton.value?.focus();
}

function openSettings() {
  settingsOpen.value = true;
}

async function newChat() {
  if (
    draft.value &&
    !(await confirm("Starting a new chat clears your current draft.", "Discard draft?", "Discard"))
  )
    return;
  draft.value = "";
  if (sidebarDrawer.value) sidebarOpen.value = false;
  if (detailsDrawer.value) detailsOpen.value = false;
  await nextTick();
  composer.value?.focus();
}

const actions = { newChat, sidebar: toggleSidebar, context: toggleDetails, settings: openSettings };
function handleKey(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || confirming.value || settingsOpen.value) return;
  if (event.key === "Escape") {
    if (detailsOpen.value) void toggleDetails();
    else if (sidebarDrawer.value) void toggleSidebar();
    return;
  }
  const shortcut = shortcutFor(event);
  if (shortcut) {
    event.preventDefault();
    if (!event.repeat) void actions[shortcut]();
  }
}
onMounted(() => {
  window.addEventListener("resize", resize);
  window.addEventListener("keydown", handleKey);
});
onUnmounted(() => {
  window.removeEventListener("resize", resize);
  window.removeEventListener("keydown", handleKey);
});
</script>

<template>
  <div class="shell">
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
      <ChatSidebar @collapse="toggleSidebar" @settings="openSettings" @new-chat="newChat" />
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
            @click="newChat"
          >
            <SquarePen :size="18" />
          </button>
        </template>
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
      <div class="conversation">
        <ChatComposer ref="composer" v-model="draft" />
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
        :max="340"
        label="Chat details width"
      />
      <ChatDetails ref="details" :draft="draft" @close="toggleDetails" />
    </aside>
    <SettingsView v-if="settingsOpen" @close="settingsOpen = false" />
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
header [aria-label="Open chat details"] {
  margin-left: auto;
}
.conversation {
  flex: 1;
  display: flex;
  flex-direction: column;
  padding-inline: clamp(18px, 4vw, 48px);
  overflow: auto;
  container-type: inline-size;
}
</style>
