<script setup lang="ts">
import { ArrowUpCircle, X } from "@lucide/vue";
import { useUpdater } from "../composables/useUpdater";

const updates = useUpdater();
defineEmits<{ review: [] }>();
</script>

<template>
  <div
    v-if="updates.available && !updates.dismissed"
    class="banner"
    role="status"
    data-testid="update-banner"
  >
    <ArrowUpCircle :size="16" />
    <span>UAW {{ updates.available.version }} is available</span>
    <button class="re-button" data-variant="ghost" @click="$emit('review')">Review update</button>
    <button
      class="re-button icon"
      data-variant="ghost"
      aria-label="Dismiss update"
      @click="updates.dismissed = true"
    >
      <X :size="16" />
    </button>
  </div>
</template>

<style scoped>
.banner {
  background: var(--active);
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 6px 12px;
  font-size: 13px;
  overflow-wrap: anywhere;
}
svg,
button {
  flex: none;
}
</style>
