<script setup lang="ts">
import { FileText, CodeXml, Globe, Atom, PenTool, Workflow } from "@lucide/vue";
import { formats, type Format } from "../../types/artifact";

defineProps<{ format: Format }>();
const icons = {
  markdown: FileText,
  code: CodeXml,
  html: Globe,
  react: Atom,
  svg: PenTool,
  mermaid: Workflow,
};
</script>
<template>
  <span class="format" :class="format" :title="formats[format]">
    <component :is="icons[format]" :size="17" />
  </span>
</template>
<style scoped>
.format {
  display: grid;
  flex: none;
  place-items: center;
  width: 30px;
  height: 30px;
  border-radius: 9px;
  color: var(--accent);
  background: color-mix(in srgb, currentColor 11%, transparent);
}
.react,
.markdown {
  color: light-dark(#236ca0, #88cff2);
}
.html,
.svg {
  color: light-dark(#a54a24, #f2a084);
}
</style>
