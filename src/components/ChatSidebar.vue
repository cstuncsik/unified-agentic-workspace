<script setup lang="ts">
import { Folder, PanelLeft, Plus, Search, Settings2, Shapes, Clock3 } from "@lucide/vue";
import { useChatStore } from "../stores/chat";
import { hint } from "../shortcuts";

defineEmits<{ collapse: []; newChat: []; open: [id: string]; settings: [] }>();
const chat = useChatStore();
const planned = [
  { label: "Search chats", icon: Search },
  { label: "Projects", icon: Folder },
  { label: "Artifacts", icon: Shapes },
  { label: "Automations", icon: Clock3 },
];
</script>

<template>
  <div class="sidebar-content">
    <header>
      <img src="/uaw.svg" alt="" width="25" height="25" />
      <strong title="Unified Agentic Workspace">UAW</strong>
      <button
        class="re-button icon"
        data-variant="ghost"
        aria-label="Collapse sidebar"
        :title="`Collapse sidebar (${hint('sidebar')})`"
        @click="$emit('collapse')"
      >
        <PanelLeft :size="18" />
      </button>
    </header>
    <nav aria-label="Workspace">
      <button
        class="re-button new"
        data-variant="ghost"
        :aria-current="chat.current ? undefined : 'page'"
        :disabled="chat.busy"
        @click="$emit('newChat')"
      >
        <Plus :size="19" /> New chat <kbd aria-hidden="true">{{ hint("newChat") }}</kbd>
      </button>
      <button
        v-for="item in planned"
        :key="item.label"
        class="planned"
        disabled
        title="Planned for a future update"
      >
        <component :is="item.icon" :size="18" /> {{ item.label }}
      </button>
    </nav>
    <section aria-label="Chat history">
      <h2>Starred</h2>
      <p>No starred chats</p>
      <h2>Recents</h2>
      <div v-if="chat.recents.length" class="recents">
        <button
          v-for="recent in chat.recents"
          :key="recent.id"
          class="re-button"
          data-variant="ghost"
          data-testid="recent-chat"
          :aria-current="chat.current?.id === recent.id ? 'page' : undefined"
          :disabled="chat.busy"
          :title="recent.preview"
          @click="$emit('open', recent.id)"
        >
          <span>{{ recent.preview }}</span>
        </button>
      </div>
      <p v-else>No chats yet</p>
    </section>
    <footer>
      <button class="re-button" data-variant="ghost" @click="$emit('settings')">
        <Settings2 :size="18" /> Settings <kbd aria-hidden="true">{{ hint("settings") }}</kbd>
      </button>
    </footer>
  </div>
</template>

<style scoped>
.sidebar-content {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: auto;
  padding: 0 13px;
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
.recents {
  margin: 0 -12px;
  display: grid;
  gap: 2px;
}
.recents button {
  min-width: 0;
  justify-content: flex-start;
  padding-inline: 12px;
  height: 36px;
  font-size: 13px;
  font-weight: 450;
}
.recents [aria-current="page"]:disabled {
  opacity: 1;
}
.recents span {
  overflow: hidden;
  text-overflow: ellipsis;
}
[aria-current="page"] {
  color: var(--accent);
  background: var(--active);
  font-weight: 600;
}
[aria-current="page"]:hover {
  background: color-mix(in srgb, var(--accent) 21%, transparent);
}
.new kbd {
  color: inherit;
  font-weight: 450;
}
.planned {
  background: transparent;
  border: 0;
  opacity: 1;
  cursor: default;
  color: var(--re-color-text-muted);
  font-weight: 450;
  padding-left: 14px;
}
section {
  padding-inline: 14px;
  min-height: 0;
  overflow: auto;
}
h2 {
  font-size: 12px;
  font-weight: 600;
  color: var(--re-color-text-muted);
  margin: 28px 0 9px;
}
p {
  font-size: 13px;
  color: var(--re-color-text-subtle);
}
footer {
  margin-top: auto;
  padding: 16px 0 13px;
}
</style>
