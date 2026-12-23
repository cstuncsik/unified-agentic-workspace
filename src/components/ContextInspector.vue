<script setup lang="ts">
import { ref, shallowRef, watch } from "vue";
import { inspectChat } from "../api/chat";
import { useChatStore } from "../stores/chat";
import { useLibraryStore } from "../stores/library";
import type { Review } from "../types/chat";
import ContextList from "./ContextList.vue";

const chat = useChatStore();
const library = useLibraryStore();
const review = shallowRef<Review>();
const status = ref("");

// A read-only Rust plan. Clear before navigation, then debounce draft
// edits and ignore any response that belongs to a previous input.
watch(
  [() => chat.request(), () => chat.active, () => library.current, () => library.reading],
  ([input, active, , processing], _, onCleanup) => {
    review.value = undefined;
    if (active) {
      status.value = "Context will update when this response finishes.";
      return;
    }
    if (processing) {
      status.value = "Processing files on this device…";
      return;
    }
    if (!input) {
      status.value =
        chat.toolWarning || "Choose a model to preview the request and context limits.";
      return;
    }
    status.value = "Checking context…";
    let stale = false;
    const timer = setTimeout(async () => {
      try {
        const result = await inspectChat(input);
        if (stale) return;
        review.value = result;
        status.value = "";
      } catch (e) {
        if (!stale)
          status.value =
            typeof e === "string" ? e : "Couldn’t inspect context. Reopen this panel to retry.";
      }
    }, 140);
    onCleanup(() => {
      stale = true;
      clearTimeout(timer);
    });
  },
  { immediate: true },
);
</script>

<template>
  <section data-testid="context-inspector">
    <p v-if="status" role="status">{{ status }}</p>
    <template v-else-if="review">
      <h3>{{ review.model }} · {{ review.accountName }}</h3>
      <p>{{ review.endpoint }}</p>
      <ContextList :review="review" />
    </template>
  </section>
</template>

<style scoped>
section {
  overflow-wrap: anywhere;
  padding: 0 0 16px;
  border-bottom: 1px solid var(--re-color-border);
}
h3 {
  font-size: 13px;
  font-weight: 570;
}
p {
  font-size: 12px;
  color: var(--re-color-text-muted);
  margin-block: 2px 14px;
}
</style>
