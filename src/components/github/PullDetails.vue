<script setup lang="ts">
import { computed } from "vue";
import { GitCommitHorizontal, MessageSquareText, ListChecks, Clock3, RefreshCw } from "@lucide/vue";
import { useGithub } from "../../stores/github";

const props = defineProps<{ chatId: string; interactive?: boolean }>();
const github = useGithub();
const row = computed(() => github.rows[props.chatId]);
const pull = computed(() => row.value?.pull);
function date(raw: string) {
  return new Date(raw).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}
</script>
<template>
  <div v-if="pull" class="pull-details">
    <div class="meta">
      <b>{{ pull.repository }} #{{ pull.number }}</b
      ><span>{{ pull.state }}</span>
    </div>
    <strong dir="auto">{{ pull.title }}</strong>
    <div>
      <GitCommitHorizontal :size="15" /> Head <code>{{ pull.head.slice(0, 8) }}</code>
    </div>
    <div><Clock3 :size="14" /> Cached {{ date(pull.updated) }}</div>
    <template v-for="part in ['reviews', 'checks'] as const" :key="part">
      <div class="summary">
        <component :is="part === 'reviews' ? MessageSquareText : ListChecks" :size="15" />
        <b>{{ part === "reviews" ? "Reviews" : "Checks" }}</b>
        <button
          v-if="interactive"
          class="re-button icon"
          data-variant="ghost"
          :aria-label="'Refresh ' + part"
          :title="'Refresh ' + part"
          :disabled="row.busy"
          @click="github.refresh(chatId, part)"
        >
          <RefreshCw :size="13" />
        </button>
      </div>
      <div v-if="pull[part]">{{ pull[part].label }} · {{ date(pull[part].updated) }}</div>
      <small v-if="row.errors[part]">{{ row.errors[part] }}</small>
      <div v-else-if="!pull[part]">{{ row.busy ? "Refreshing…" : "Unavailable" }}</div>
    </template>
    <small v-if="row.errors.pull">{{ row.errors.pull }}</small>
    <small v-if="row.errors.open" role="alert">{{ row.errors.open }}</small>
  </div>
</template>

<style scoped>
.pull-details {
  display: grid;
  gap: 4px;
  color: var(--re-color-text-muted);
  font-size: 12px;
  line-height: 1.45;
  font-weight: 430;
  overflow-wrap: anywhere;
  white-space: normal;
}
.pull-details > div {
  display: flex;
  align-items: center;
  gap: 6px;
}
strong,
b {
  font-weight: 570;
  color: var(--re-color-text);
}
strong {
  font-size: 14px;
  max-height: 5.8em;
  overflow: auto;
}
.meta {
  justify-content: space-between;
}
.meta span {
  text-transform: capitalize;
  padding: 1px 7px;
  background: var(--re-color-bg-muted);
  border-radius: 7px;
  color: var(--re-color-text);
}
.summary {
  border-top: 1px solid var(--re-color-border);
  padding-top: 6px;
  margin-top: 3px;
}
button.icon {
  margin-left: auto;
  width: 22px;
  height: 22px;
}
small {
  color: var(--re-color-danger-text);
  font-size: 12px;
}
</style>
