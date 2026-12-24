<script setup lang="ts">
import { computed } from "vue";
import type { Limits } from "../../types/tools";

defineProps<{ delegate: boolean }>();
const limits = defineModel<Limits>({ required: true });
const cap = computed<number | "">({
  get: () => limits.value.spendUsd ?? "",
  set: (value) => (limits.value.spendUsd = value === "" ? null : value),
});
const fields = [
  ["seconds", "Time (seconds)", 5, 3600],
  ["requests", "Model requests", 1, 64],
  ["concurrency", "Concurrent tasks", 1, 8],
  ["children", "Child runs", 0, 24],
  ["depth", "Nesting levels", 0, 5],
] as const;
</script>
<template>
  <div class="limits">
    <label v-for="[key, label, min, max] in fields" :key="key"
      >{{ label }}
      <input
        class="re-input"
        v-model.number="limits[key]"
        :data-testid="'limit-' + key"
        type="number"
        :min="min"
        :max="max"
        required
      />
    </label>
    <label
      >Hard cap (USD)
      <input
        class="re-input"
        data-testid="limit-spendUsd"
        type="number"
        v-model.number="cap"
        min="0.000001"
        max="100000"
        step="any"
        placeholder="None"
      />
    </label>
  </div>
  <p v-if="delegate && (!limits.children || !limits.depth)" role="alert">
    Delegation requires at least one child and one nesting level.
  </p>
  <p v-if="cap !== ''">
    Hard caps require gpt-4o-mini at the standard OpenAI endpoint with search, MCP, installed agents
    and command execution off. Each request reserves the maximum cost. To use time and request
    limits alone, clear this field.
  </p>
</template>
<style scoped>
.limits {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  margin-block: 12px;
  gap: 10px 14px;
}
.limits label {
  font-size: 13px;
  margin: 0;
  min-width: 0;
}
.limits input {
  min-width: 0;
}
@media (max-width: 510px) {
  .limits {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
</style>
