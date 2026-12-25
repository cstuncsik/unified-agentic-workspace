<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, watch } from "vue";
import {
  CalendarClock,
  ChevronRight,
  CornerDownRight,
  Ellipsis,
  GitFork,
  Folder,
  MessageCircleDashed,
  MessageSquare,
  PanelLeft,
  Plus,
  Search,
  Settings2,
  Star,
  Shapes,
  X,
} from "@lucide/vue";
import { useLibraryStore } from "../stores/library";
import { useChatStore } from "../stores/chat";
import { useArtifactsStore } from "../stores/artifacts";
import { useChatSearch } from "../composables/useChatSearch";
import { hint } from "../shortcuts";
import type { RecentChat, SearchHit } from "../types/chat";
import { shortcut, visibleTree, type ChatRow } from "../utils/chatTree";
import ChatActions from "./ChatActions.vue";
import PullBadge from "./github/PullBadge.vue";
import ChatActivity from "./ChatActivity.vue";

const emit = defineEmits<{
  collapse: [];
  newChat: [];
  temporary: [];
  open: [id: string, runId?: string];
  settings: [];
  automations: [];
  created: [];
}>();
const chat = useChatStore();
const artifacts = useArtifactsStore();
const library = useLibraryStore();
const history = ref<HTMLElement>();
const archiveOpen = ref(false);
const menu = shallowRef<{ id: string; anchor: DOMRect; pointer: boolean }>();
const menuItem = computed(() => menu.value && chat.byId.get(menu.value.id));
const selected = computed(() => chat.current?.id);
const sections = computed(() => [
  {
    title: "Starred",
    id: "starred",
    rows: chat.recents.filter((c) => c.starred && !c.archived).map(shortcut),
  },
  { title: "Recents", id: "recent", rows: visibleTree(chat.recents, chat.byId) },
  { title: "Archived", id: "archived", rows: chat.recents.filter((c) => c.archived).map(shortcut) },
]);
watch(
  () => selected.value && chat.byId.get(selected.value)?.archived,
  (archived) => {
    if (archived) archiveOpen.value = true;
  },
  { immediate: true },
);

const searching = ref(false);
const searchButton = ref<HTMLButtonElement>();
const searchBox = ref<HTMLInputElement>();
const { query, term, message, results } = useChatSearch();

async function focusSearch() {
  searching.value = true;
  await nextTick();
  searchBox.value?.focus();
  searchBox.value?.select();
}
defineExpose({ focusSearch });

function clearSearch() {
  searching.value = false;
  query.value = "";
}

function escape(event: KeyboardEvent) {
  if (menu.value || !searching.value) return;
  event.preventDefault();
  void dismissSearch();
}

async function dismissSearch() {
  clearSearch();
  await nextTick();
  searchButton.value?.focus();
}

function reveal(hit?: SearchHit) {
  if (!hit) return;
  clearSearch();
  emit("open", hit.id, hit.runId ?? undefined);
}

// Scrolling is deliberately separate from selection. A restored, collapsed
// path stays collapsed until the user follows a link or a search result.
const visibleSelection = computed(
  () =>
    sections.value.find(
      (section) =>
        section.id !== "starred" && section.rows.some((row) => row.chat.id === selected.value),
    )?.id,
);
watch(
  [selected, term, visibleSelection],
  () => {
    if (term.value) return;
    history.value
      ?.querySelector('.entry[aria-current="page"]')
      ?.scrollIntoView?.({ block: "nearest" });
  },
  { flush: "post" },
);

function toggle(item: RecentChat) {
  void chat.update(item.id, { kind: "expand", value: !item.expanded });
}

function actions(event: Event, id: string) {
  menu.value = {
    id,
    anchor: (event.currentTarget as HTMLElement).getBoundingClientRect(),
    pointer: event instanceof MouseEvent && (event.detail > 0 || event.button === 2),
  };
}

async function child(id: string) {
  await chat.branch(id);
  emit("created");
}

function entries() {
  return Array.from(history.value?.querySelectorAll<HTMLButtonElement>(".entry") ?? []);
}

function move(event: KeyboardEvent, row?: ChatRow) {
  const items = entries();
  const current = items.indexOf(event.currentTarget as HTMLButtonElement);
  switch (event.key) {
    case "Home":
      items[0]?.focus();
      break;
    case "End":
      items[items.length - 1]?.focus();
      break;
    case "ArrowUp":
      (items[current - 1] ?? searchBox.value)?.focus();
      break;
    case "ArrowDown":
      items[current + 1]?.focus();
      break;
    case "ArrowLeft":
      if (!row) return;
      if (row.branch && row.chat.expanded) toggle(row.chat);
      else if (row.depth) items.find((el) => el.dataset.id === row.chat.parentId)?.focus();
      break;
    case "ArrowRight":
      if (!row?.branch) return;
      if (row.chat.expanded) items[current + 1]?.focus();
      else toggle(row.chat);
      break;
    case "F10":
      if (!event.shiftKey || !row) return;
      actions(event, row.chat.id);
      break;
    default:
      return;
  }
  event.preventDefault();
}
</script>

<template>
  <div class="sidebar-content" @keydown.esc="escape">
    <header>
      <img src="/uaw.svg" alt="" width="25" height="25" />
      <strong title="Unified Agentic Workspace">UAW</strong>
      <button
        class="re-button icon"
        data-variant="ghost"
        aria-label="Collapse sidebar"
        :title="`Collapse sidebar (${hint('sidebar')})`"
        @click="emit('collapse')"
      >
        <PanelLeft :size="18" />
      </button>
    </header>
    <nav aria-label="Workspace">
      <button
        class="re-button new"
        data-variant="ghost"
        :aria-current="chat.current || artifacts.page ? undefined : 'page'"
        @click="
          clearSearch();
          emit('newChat');
        "
      >
        <Plus :size="19" /> New chat <kbd aria-hidden="true">{{ hint("newChat") }}</kbd>
      </button>
      <button
        class="re-button"
        data-variant="ghost"
        aria-label="Temporary chat"
        title="Start a saved chat without memory"
        @click="
          clearSearch();
          emit('temporary');
        "
      >
        <MessageCircleDashed :size="18" /> Temporary chat
      </button>
      <button
        v-if="!searching"
        ref="searchButton"
        class="re-button"
        data-variant="ghost"
        @click="focusSearch"
      >
        <Search :size="18" /> Search chats <kbd aria-hidden="true">{{ hint("search") }}</kbd>
      </button>
      <div v-else class="search">
        <Search :size="16" />
        <input
          ref="searchBox"
          v-model="query"
          placeholder="Search chats"
          aria-label="Search chats"
          @keydown.enter.prevent="!$event.isComposing && reveal(results[0]?.hit)"
          @keydown.down.prevent="entries()[0]?.focus()"
        />
        <button
          class="re-button icon"
          data-variant="ghost"
          aria-label="Close search"
          @click="dismissSearch"
        >
          <X :size="15" />
        </button>
      </div>
      <button
        class="re-button"
        data-variant="ghost"
        aria-label="Artifacts"
        :aria-pressed="!!artifacts.page"
        @click="
          clearSearch();
          artifacts.browse();
        "
      >
        <Shapes :size="18" /> Artifacts
      </button>
      <button
        class="re-button"
        data-variant="ghost"
        aria-label="Automations"
        aria-haspopup="dialog"
        @click="
          clearSearch();
          emit('automations');
        "
      >
        <CalendarClock :size="18" /> Automations
      </button>
    </nav>
    <section ref="history" aria-label="Chat history">
      <template v-if="term">
        <h2 role="status">
          {{ message || `${results.length} ${results.length === 1 ? "result" : "results"}` }}
        </h2>
        <button
          v-for="result in results"
          :key="result.hit.id"
          class="entry result re-button"
          data-variant="ghost"
          data-testid="search-result"
          :title="result.item?.preview"
          @click="reveal(result.hit)"
          @keydown="move($event)"
        >
          <small v-if="result.path" :title="result.path">{{ result.path }}</small>
          <b v-if="result.hit.runId">{{ result.item?.preview }}</b>
          <component :is="result.hit.runId ? 'span' : 'b'">
            {{ result.before }}<mark v-if="result.match">{{ result.match }}</mark
            >{{ result.after }}
          </component>
          <small v-if="result.item?.archived">Archived</small>
        </button>
      </template>
      <template v-else>
        <div class="projects">
          <h2>Projects</h2>
          <button
            class="re-button icon"
            data-variant="ghost"
            aria-label="New project"
            title="New project"
            @click="library.projectSheet = null"
          >
            <Plus :size="16" />
          </button>
        </div>
        <button
          v-for="project in library.projects"
          :key="project.id"
          class="re-button project"
          data-variant="ghost"
          :title="project.name"
          :aria-label="'Open project ' + project.name"
          :class="{ member: project.id === chat.summary?.projectId }"
          @click="library.projectSheet = project.id"
        >
          <Folder :size="16" />
          <span>{{ project.name }}</span>
        </button>
        <button
          v-if="!library.projects.length"
          class="re-button project empty"
          data-variant="ghost"
          @click="library.projectSheet = null"
        >
          <Folder :size="16" /> Create a project
        </button>
        <template v-for="section in sections" :key="section.id">
          <button
            v-if="section.id === 'archived' && section.rows.length"
            class="re-button archive"
            data-variant="ghost"
            aria-label="Archived chats"
            :aria-expanded="archiveOpen"
            @click="archiveOpen = !archiveOpen"
          >
            <ChevronRight :size="14" /> Archived · {{ section.rows.length }}
            <ChatActivity
              v-if="!archiveOpen"
              collapsed
              :states="section.rows.flatMap((row) => row.activity)"
            />
          </button>
          <h2 v-else-if="section.id === 'recent' || section.rows.length">{{ section.title }}</h2>
          <p v-if="section.id === 'recent' && !section.rows.length">No chats yet</p>
          <div
            v-if="section.id !== 'archived' || archiveOpen"
            class="re-tree"
            :class="section.id"
            :aria-label="section.title"
            role="group"
          >
            <div
              v-for="row in section.rows"
              :key="row.chat.id"
              class="re-tree__row"
              :class="{
                active: section.id !== 'starred' && selected === row.chat.id,
                nested: row.depth,
                scoped: row.chat.projectId || row.chat.temporary,
              }"
              :style="{ '--depth': Math.min(row.depth, 5) }"
              @contextmenu.prevent="actions($event, row.chat.id)"
            >
              <button
                v-if="row.branch"
                class="re-button icon"
                data-variant="ghost"
                :aria-label="`${row.chat.expanded ? 'Collapse' : 'Expand'} ${row.chat.preview}`"
                :aria-expanded="row.chat.expanded"
                @click="toggle(row.chat)"
              >
                <ChevronRight :size="15" />
              </button>
              <button
                class="entry"
                :data-testid="section.id + '-chat'"
                :data-id="section.id === 'recent' ? row.chat.id : undefined"
                :aria-current="
                  section.id !== 'starred' && selected === row.chat.id ? 'page' : undefined
                "
                :title="row.chat.preview"
                @click="
                  clearSearch();
                  emit('open', row.chat.id);
                "
                @keydown="move($event, row)"
              >
                <Star v-if="section.id === 'starred'" :size="15" />
                <GitFork v-else-if="row.chat.relation === 'fork'" aria-label="Fork" :size="15" />
                <CornerDownRight v-else-if="!row.branch && row.chat.parentId" :size="15" />
                <MessageSquare v-else-if="!row.branch" :size="15" />
                <span class="re-tree__label"
                  >{{ row.chat.preview }}
                  <small v-if="row.chat.projectId || row.chat.temporary">
                    {{
                      [
                        row.chat.temporary ? "Temporary" : "",
                        row.chat.projectId && library.byId.get(row.chat.projectId)?.name,
                      ]
                        .filter(Boolean)
                        .join(" · ")
                    }}
                  </small>
                </span>
              </button>
              <PullBadge
                v-if="row.chat.checkoutId"
                :key="row.chat.checkoutId"
                :chat-id="row.chat.id"
                :checkout-id="row.chat.checkoutId"
              />
              <ChatActivity
                v-if="row.activity.length"
                :states="row.activity"
                :collapsed="row.branch && !row.chat.expanded"
              />
              <button
                class="re-button icon more"
                data-variant="ghost"
                aria-haspopup="dialog"
                :aria-label="`Actions for ${section.id === 'starred' ? 'starred ' : ''}${row.chat.preview}`"
                title="Chat actions"
                @click="actions($event, row.chat.id)"
              >
                <Ellipsis :size="17" />
              </button>
            </div>
          </div>
        </template>
      </template>
    </section>
    <footer>
      <button class="re-button" data-variant="ghost" @click="emit('settings')">
        <Settings2 :size="18" /> Settings <kbd aria-hidden="true">{{ hint("settings") }}</kbd>
      </button>
    </footer>
    <ChatActions
      v-if="menu && menuItem"
      :item="menuItem"
      :anchor="menu.anchor"
      :opened-by-pointer="menu.pointer"
      @child="child"
      @close="menu = undefined"
    />
  </div>
</template>

<style scoped>
.sidebar-content {
  height: 100%;
  display: flex;
  flex-direction: column;
  container-type: inline-size;
  overflow: hidden auto;
  padding: 0 6px;
}
header,
nav,
footer {
  margin-inline: 6px;
}
header,
nav > *,
footer button {
  display: flex;
  align-items: center;
  gap: 11px;
  justify-content: flex-start;
  flex-shrink: 0;
  padding-inline: 12px;
  width: 100%;
  height: 39px;
}
header {
  padding: 0 2px 0 9px;
  gap: 9px;
  width: auto;
  height: 62px;
  margin-bottom: 11px;
}
strong {
  letter-spacing: -0.04em;
  font-weight: 710;
  font-size: 19px;
}
header button,
kbd {
  margin-left: auto;
}
.new {
  margin-bottom: 5px;
}
.new[aria-current="page"],
nav [aria-pressed="true"],
.active {
  color: var(--accent);
  background: var(--active);
  font-weight: 600;
}
.new kbd {
  color: inherit;
  font-weight: 450;
}
section {
  min-height: 0;
  overflow: hidden auto;
  padding: 0 6px 6px;
}
h2,
.archive {
  font-size: 12px;
  font-weight: 600;
  color: var(--re-color-text-muted);
  margin: 24px 0 8px;
  padding-inline: 12px;
}
.archive {
  width: 100%;
  justify-content: flex-start;
  margin-top: 12px;
}
p {
  font-size: 13px;
  color: var(--re-color-text-subtle);
  padding-inline: 12px;
}
.re-tree__row {
  --indent: calc(var(--step, 11px) * var(--depth));
  position: relative;
  padding: 0 4px 0 calc(5px + var(--indent));
  height: 36px;
  gap: 1px;
  border-radius: 9px;
  font-size: 13px;
  font-weight: 450;
  margin: 2px 0;
}
.projects {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin: 16px 2px 3px 0;
}
.projects h2 {
  margin: 0;
}
.projects .icon {
  width: 28px;
  height: 28px;
}
.project {
  height: 34px;
  width: 100%;
  justify-content: flex-start;
  gap: 9px;
  font-size: 13px;
  font-weight: 480;
  padding-inline: 11px;
}
.project.empty,
.project svg,
.entry .re-tree__label small {
  color: var(--re-color-text-muted);
}
.project.member,
.project.member svg {
  color: var(--accent);
}
.project span,
.entry .re-tree__label small {
  display: block;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.entry .re-tree__label small {
  font-size: 11px;
  font-weight: 420;
  line-height: 1.45;
}
.re-tree__row.scoped {
  height: 46px;
}
.nested::before {
  position: absolute;
  content: "";
  left: 17px;
  width: var(--indent);
  top: -2px;
  bottom: 0;
  background: repeating-linear-gradient(
    to right,
    var(--re-color-border) 0 1px,
    transparent 1px var(--step, 11px)
  );
  pointer-events: none;
}
.re-tree__row.active:hover {
  background: color-mix(in srgb, var(--accent) 21%, transparent);
}
.re-tree__row button.icon {
  width: 25px;
  height: 27px;
}
[aria-expanded="true"] svg {
  transform: rotate(90deg);
}
.re-tree__row .entry {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: 1;
  min-width: 0;
  height: 100%;
  border: none;
  background: transparent;
  font-size: 13px;
  color: inherit;
  text-align: left;
  padding: 0 3px;
  border-radius: 6px;
}
.entry svg {
  margin-left: 3px;
  color: var(--re-color-text-muted);
}
.active .entry,
.active .entry svg {
  color: var(--accent);
  font-weight: 600;
}
.starred .entry svg {
  color: var(--accent);
  fill: var(--active);
}
@media (hover: hover) {
  .re-tree__row:not(:hover, :focus-within, .active) .more {
    position: absolute;
    right: 4px;
    opacity: 0;
    pointer-events: none;
  }
}
.search {
  padding-right: 2px;
  gap: 8px;
  border-radius: 9px;
  background: var(--re-color-bg);
  border: 1px solid var(--re-color-border-strong);
}
.search:focus-within {
  outline: 2px solid var(--accent);
}
.entry:focus-visible,
.search input:focus-visible {
  box-shadow: none;
}
.search input:focus-visible {
  outline: none;
}
input {
  border: none;
  min-width: 0;
  background: transparent;
  color: inherit;
  outline: none;
}
.entry.result {
  display: block;
  width: 100%;
  height: auto;
  padding: 9px 11px;
  text-align: left;
  white-space: normal;
  overflow-wrap: anywhere;
  font-size: 13px;
  line-height: 1.5;
}
.result small,
.result b {
  display: block;
  font-weight: 600;
  margin-bottom: 3px;
}
.result small,
.result span {
  color: var(--re-color-text-muted);
  font-size: 12px;
  font-weight: 450;
}
mark {
  color: var(--accent);
  background: var(--active);
}
footer {
  margin-top: auto;
  padding: 16px 0 13px;
}
@container (width < 215px) {
  kbd {
    display: none;
  }
  section {
    --step: 8px;
  }
  .nested::before {
    left: 14px;
  }
}
@media (max-width: 759px) {
  nav > *,
  footer button {
    padding-inline: 7px;
  }
}
</style>
