<script setup lang="ts">
import { computed, ref } from "vue";
import { Archive, ChevronRight, Ellipsis, GitFork, X } from "@lucide/vue";
import type { RecentChat } from "../types/chat";

const props = defineProps<{ path: RecentChat[] }>();
const emit = defineEmits<{ open: [id: string] }>();
const list = ref<HTMLDialogElement>();
const ancestors = computed(() => props.path.slice(0, -1));
const current = computed(() => props.path[props.path.length - 1]);
function jump(id: string) {
  list.value?.close();
  emit("open", id);
}
</script>

<template>
  <nav v-if="current" aria-label="Conversation path">
    <div class="crumbs">
      <button
        v-if="ancestors.length"
        class="re-button icon more"
        :class="{ deep: ancestors.length > 3, single: ancestors.length === 1 }"
        data-variant="ghost"
        title="Show all ancestors"
        aria-label="Show all ancestors"
        @click="list?.showModal()"
      >
        <Ellipsis :size="17" />
      </button>
      <template v-for="(parent, index) in ancestors.slice(-3)" :key="parent.id">
        <button
          class="re-button ancestor"
          :class="{
            closest: parent.id === current.parentId,
            earlier: index === 0 && ancestors.length > 3,
          }"
          data-variant="ghost"
          :title="parent.preview"
          @click="jump(parent.id)"
        >
          <span>{{ parent.preview }}</span>
        </button>
        <ChevronRight :size="14" aria-hidden="true" />
      </template>
      <GitFork v-if="current.relation === 'fork'" class="fork" :size="16" aria-label="Fork" />
      <strong aria-current="page" :title="current.preview">{{ current.preview }}</strong>
      <Archive v-if="current.archived" :size="16" aria-label="Archived" />
    </div>
    <dialog ref="list" class="re-dialog" aria-label="All ancestors">
      <div class="re-dialog__header">
        <h2 class="re-dialog__title">Conversation path</h2>
        <button
          class="re-button icon"
          data-variant="ghost"
          aria-label="Close path"
          @click="list?.close()"
        >
          <X :size="16" />
        </button>
      </div>
      <div class="re-dialog__body">
        <button
          v-for="(item, index) in ancestors"
          :key="item.id"
          class="re-button"
          data-variant="ghost"
          @click="jump(item.id)"
        >
          <small>{{ index + 1 }}</small> {{ item.preview }}
        </button>
      </div>
    </dialog>
  </nav>
</template>

<style scoped>
nav {
  min-width: 0;
  flex: 1;
  container-type: inline-size;
}
.crumbs {
  display: flex;
  align-items: center;
  padding-inline: 4px 8px;
  color: var(--re-color-text-muted);
}
.ancestor {
  padding-inline: 6px;
  font-size: 13px;
  min-width: 0;
  max-width: 23%;
  color: inherit;
}
span,
strong {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
strong {
  padding-inline: 6px;
  font-size: 14px;
  font-weight: 570;
  color: var(--re-color-text);
}
.fork {
  color: var(--accent);
  margin-left: 5px;
}
.more:not(.deep),
.earlier,
.earlier + svg {
  display: none;
}
@container (width < 580px) {
  .more:not(.deep, .single) {
    display: inline-flex;
  }
  .ancestor:not(.closest),
  .ancestor:not(.closest) + svg {
    display: none;
  }
  .closest {
    max-width: 38%;
  }
}
@container (width < 260px) {
  .more:not(.deep) {
    display: inline-flex;
  }
  .ancestor,
  .ancestor + svg {
    display: none;
  }
}
@container (width < 145px) {
  .crumbs > svg {
    display: none;
  }
}
dialog {
  margin: auto;
  width: min(430px, 92vw);
  border-radius: 18px;
  background: var(--re-color-bg);
}
.re-dialog__body button {
  justify-content: flex-start;
  white-space: normal;
  overflow-wrap: anywhere;
  height: auto;
  text-align: left;
  padding: 9px;
  width: 100%;
}
small {
  color: var(--re-color-text-muted);
}
</style>
