<script setup lang="ts">
import { computed } from "vue";
import type { Action } from "../../types/tools";
import { literal, toolJson } from "../../utils/tools";

interface FileContent {
  text: string;
  mode: string;
}
interface Review {
  request: { message?: string; program?: string; args?: string[]; path?: string };
  review: {
    changes?: { path: string; before: FileContent | null; after: FileContent }[];
    preview?: string;
    author?: string;
    email?: string;
    executable?: string;
  };
}
const props = defineProps<{ call: Action }>();
const body = computed(() => props.call.arguments as Review);
const request = computed(() => body.value.request);
const review = computed(() => body.value.review);
</script>

<template>
  <div class="coding" data-testid="coding-review">
    <template v-if="review.author">
      <strong>{{ literal(request.message ?? "") }}</strong>
      <small
        >{{ literal(review.author) }} &lt;{{ literal(review.email ?? "") }}&gt; · Unrelated staging
        stays intact</small
      >
    </template>
    <template v-if="review.executable">
      <strong>Executable and arguments · No implicit shell</strong>
      <pre tabindex="0">{{ toolJson([review.executable, ...(request.args ?? [])]) }}</pre>
    </template>
    <div v-for="file in review.changes" :key="file.path">
      <strong>{{ literal(file.path) }}</strong>
      <div class="changes" tabindex="0" :aria-label="'Changes to ' + file.path" role="group">
        <template v-if="file.before">
          <small>Before · {{ file.before.mode }}</small>
          <pre class="removed">{{ literal(file.before.text) }}</pre>
        </template>
        <small>{{ file.before ? "After" : "New file" }} · {{ file.after.mode }}</small>
        <pre class="added">{{ literal(file.after.text) }}</pre>
      </div>
    </div>
    <template v-if="review.preview !== undefined">
      <strong>{{ request.path ?? "Changes against HEAD" }}</strong>
      <pre tabindex="0">{{ literal(review.preview) || "No content" }}</pre>
    </template>
    <details>
      <summary>Exact inputs and checkout snapshot</summary>
      <pre tabindex="0">{{ toolJson(call.arguments) }}</pre>
    </details>
  </div>
</template>

<style scoped>
.coding {
  margin-block: 10px;
  overflow-wrap: anywhere;
  font-size: 12px;
}
strong,
small {
  display: block;
}
strong {
  font-weight: 580;
  margin-top: 8px;
}
small {
  font-size: 11px;
  color: var(--re-color-text-muted);
  margin: 4px 0;
}
pre,
.changes {
  overflow: auto;
  max-height: 32vh;
}
pre {
  font:
    12px/1.55 ui-monospace,
    monospace;
  background: var(--re-color-bg-muted);
  padding: 9px 12px;
  border-radius: 8px;
  white-space: pre-wrap;
  margin: 4px 0 8px;
}
.changes pre {
  overflow: visible;
  max-height: none;
  border-left: 3px solid;
}
.changes .removed {
  border-color: light-dark(#c74639, #e08077);
  background: color-mix(in srgb, #c74639 8%, var(--re-color-bg));
}
.changes .added {
  border-color: light-dark(#138067, #71dab7);
  background: color-mix(in srgb, #13ac7e 10%, var(--re-color-bg));
}
summary {
  cursor: pointer;
  color: var(--accent);
  padding-block: 4px;
}
</style>
