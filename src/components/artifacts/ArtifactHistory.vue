<script setup lang="ts">
import { ArrowUpRight, ChevronRight, RotateCcw } from "@lucide/vue";
import type { Artifact, Revision } from "../../types/artifact";

const props = defineProps<{ doc: Artifact }>();
defineEmits<{ view: [version: Revision]; open: [runId: string] }>();
function describe(item: Revision) {
  if (item.kind === "restore") {
    const original = props.doc.revisions.find((r) => r.id === item.base);
    return original ? `Restored v${original.number}` : "Restored";
  }
  return item.destination ? `${item.destination.model} · ${item.destination.accountName}` : "You";
}
</script>

<template>
  <section aria-label="Saved versions">
    <div v-for="item in [...doc.revisions].reverse()" :key="item.id" class="row">
      <button
        class="re-button entry"
        data-variant="ghost"
        :aria-label="'View version ' + item.number"
        :aria-describedby="'artifact-history-' + item.number"
        :aria-current="item.id === doc.selected ? 'true' : undefined"
        :title="item.destination?.endpoint"
        @click="$emit('view', item)"
      >
        <b>v{{ item.number }}</b>
        <RotateCcw v-if="item.kind === 'restore'" :size="14" />
        <span :id="'artifact-history-' + item.number"
          >{{ describe(item) }}
          <small>
            {{
              new Date(item.createdAt).toLocaleString(undefined, {
                dateStyle: "medium",
                timeStyle: "short",
              })
            }}
            {{ item.conflict ? " · Proposed separately" : "" }}
            {{ item.id === doc.selected ? " · Current" : "" }}
            {{ item.runId && !item.originLocal ? " · Message outside this fork" : "" }}
          </small>
        </span>
        <ChevronRight :size="15" />
      </button>
      <button
        v-if="item.runId && item.originLocal"
        class="re-button icon"
        data-variant="ghost"
        :aria-label="'Go to message for version ' + item.number"
        title="Go to message"
        @click="$emit('open', item.runId)"
      >
        <ArrowUpRight :size="16" />
      </button>
    </div>
  </section>
</template>

<style scoped>
section {
  padding: 5px;
  overflow-y: auto;
}
.row {
  display: flex;
  align-items: center;
  gap: 3px;
}
.row + .row {
  margin-top: 4px;
}
.entry {
  flex: 1;
  gap: 10px;
  min-width: 0;
  height: auto;
  padding: 11px;
  font-size: 13px;
  text-align: left;
  line-height: 1.6;
}
.entry[aria-current] {
  color: var(--accent);
  background: var(--active);
}
b {
  min-width: 24px;
}
span {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
small {
  display: block;
  color: var(--re-color-text-muted);
  font-size: 12px;
  font-weight: 430;
  white-space: normal;
}
</style>
