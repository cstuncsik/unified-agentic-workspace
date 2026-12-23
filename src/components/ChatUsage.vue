<script setup lang="ts">
import { computed } from "vue";
import { ChevronDown } from "@lucide/vue";
import type { Usage } from "../types/chat";

const props = defineProps<{ usage: Usage; total?: boolean }>();
const tokens = computed(() => {
  const { input, output, estimated } = props.usage;
  if (input === null || output === null) return "Tokens unavailable";
  return `${(input + output).toLocaleString()} tokens ${estimated ? "estimated" : "reported"}`;
});
const cost = computed(() => {
  const value = props.usage.cost;
  if (value === null) return "Cost unavailable";
  if (value > 0 && value < 0.0001) return "<$0.0001 est.";
  return (
    value.toLocaleString("en-US", {
      style: "currency",
      currency: "USD",
      maximumFractionDigits: 4,
    }) + " est."
  );
});
function count(value: number | null, estimated: boolean) {
  if (value === null) return "Unavailable";
  return `${value.toLocaleString()} ${estimated ? "estimated" : "reported"}`;
}
</script>

<template>
  <details :open="total" class="usage">
    <summary>{{ tokens }} · {{ cost }} <ChevronDown :size="13" /></summary>
    <dl>
      <div>
        <dt>Input tokens</dt>
        <dd>{{ count(usage.input, usage.inputEstimated) }}</dd>
      </div>
      <div>
        <dt>Output tokens</dt>
        <dd>{{ count(usage.output, usage.outputEstimated) }}</dd>
      </div>
      <div>
        <dt>Cost (USD)</dt>
        <dd>{{ cost }}</dd>
      </div>
      <div v-if="usage.priceDate">
        <dt>Rates as of</dt>
        <dd>{{ usage.priceDate }}</dd>
      </div>
      <div v-else-if="total && usage.cost !== null">
        <dt>Rate dates</dt>
        <dd>See each reply</dd>
      </div>
    </dl>
  </details>
</template>

<style scoped>
.usage {
  color: var(--re-color-text-muted);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
summary {
  list-style: none;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 4px;
  line-height: 1.5;
}
summary::-webkit-details-marker {
  display: none;
}
summary:hover,
dd {
  color: var(--re-color-text);
}
details[open] svg {
  transform: rotate(180deg);
}
dl {
  margin: 8px 0;
  padding: 12px;
  background: var(--re-color-bg-muted);
  border-radius: 10px;
}
dl div {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 0 10px;
  line-height: 1.9;
}
</style>
