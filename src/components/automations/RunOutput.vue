<script setup lang="ts">
import { computed } from "vue";
import { renderMarkdown } from "../../utils/markdown";
import { literal } from "../../utils/tools";

// Reuse chat's sanitizer and image denial. Unchanged output stays cached
// across worker checkpoints, even while another run is still streaming.
const props = defineProps<{ text: string }>();
const html = computed(() => renderMarkdown(literal(props.text)));
</script>
<template>
  <div class="output" aria-label="Run output" tabindex="0" v-html="html"></div>
</template>
<style scoped>
.output {
  padding: 12px 14px;
  margin: 10px 0;
  border-radius: 10px;
  background: var(--re-color-bg-subtle);
  overflow: auto;
  overflow-wrap: anywhere;
  max-height: 32vh;
}
.output :deep(p) {
  color: inherit;
  font-size: inherit;
}
.output :deep(a) {
  color: var(--accent);
}
.output :deep(:is(ol, ul)) {
  padding-inline-start: 1.4em;
}
.output :deep(:is(h1, h2, h3, h4)) {
  display: block;
  font-size: 1.1em;
  margin-bottom: 0.4em;
}
.output :deep(:is(table, pre)) {
  display: block;
  max-width: 100%;
  overflow: auto;
}
.output :deep(:is(p, ol, ul, table, pre) + *) {
  margin-top: 0.65em;
}
</style>
