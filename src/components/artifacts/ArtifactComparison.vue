<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { ArrowRight } from "@lucide/vue";
import { diffLines } from "diff";
import type { Revision } from "../../types/artifact";

const props = defineProps<{
  target: Revision;
  versions: Revision[];
  compareTo: string;
  draft?: string;
}>();
const baseId = ref(props.compareTo);
const picker = ref<HTMLSelectElement>();
onMounted(() => picker.value?.focus());
const base = computed(() =>
  baseId.value ? props.versions.find((r) => r.id === baseId.value)?.source : props.draft,
);
const changes = computed(() => {
  if (base.value == null) return;
  // Bound work for long or completely unrelated documents. Never discard
  // either side when a compact line comparison isn't feasible.
  if (base.value.length + props.target.source.length > 128 * 1024) return;
  return diffLines(base.value, props.target.source, { maxEditLength: 450, timeout: 50 });
});
</script>

<template>
  <section data-testid="artifact-comparison">
    <header>
      <select ref="picker" v-model="baseId" class="re-input" aria-label="Compare against">
        <option v-if="draft != null" value="">Your draft</option>
        <option
          v-for="item in versions"
          :key="item.id"
          :value="item.id"
          :disabled="item.id === target.id"
        >
          v{{ item.number }} ·
          {{ item.destination?.model ?? (item.kind === "restore" ? "Restored" : "You") }}
        </option>
      </select>
      <ArrowRight :size="15" />
      <b>v{{ target.number }}</b>
    </header>
    <p v-if="target.source === base">These sources are identical.</p>
    <pre v-else-if="changes" tabindex="0" aria-label="Version changes"><span
      v-for="(change, i) of changes"
      :key="i"
      :class="{ added: change.added, removed: change.removed }"
    ><b>{{ change.added ? '+' : change.removed ? '−' : ' ' }}</b>{{ change.value }}</span></pre>
    <div v-else class="both">
      <p>Large change · Showing both sources</p>
      <pre tabindex="0" aria-label="Previous source" class="removed">{{ base }}</pre>
      <pre tabindex="0" aria-label="Compared source" class="added">{{ target.source }}</pre>
    </div>
  </section>
</template>

<style scoped>
section,
.both {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}
header {
  display: flex;
  align-items: center;
  gap: 8px;
  background: var(--re-color-bg-subtle);
  border-bottom: 1px solid var(--re-color-border);
  padding: 10px 12px;
}
select {
  width: auto;
  min-width: 0;
  max-width: 75%;
  cursor: pointer;
  appearance: auto;
  font: inherit;
  padding: 4px 7px;
}
p {
  padding: 12px;
  font-size: 13px;
  color: var(--re-color-text-muted);
}
pre {
  overflow: auto;
  margin: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font:
    13px/1.65 ui-monospace,
    monospace;
  tab-size: 2;
}
pre:focus-visible {
  outline-offset: -2px;
}
.both pre {
  flex: 1;
  padding: 12px;
}
pre span {
  display: block;
  padding: 3px 12px 3px 28px;
  position: relative;
}
pre b {
  position: absolute;
  left: 10px;
  user-select: none;
}
.removed {
  color: light-dark(#9e3027, #ffaca2);
  background: light-dark(#ffedea, #402427);
}
.added {
  color: light-dark(#07634f, #8ee6c5);
  background: light-dark(#e3f7f0, #143b36);
}
</style>
