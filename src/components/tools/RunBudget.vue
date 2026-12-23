<script setup lang="ts">
import { computed } from "vue";
import { ChevronDown, Timer } from "@lucide/vue";
import type { Budget } from "../../types/tools";
const { budget } = defineProps<{ budget: Budget }>();
const deadline = computed(() =>
  new Date(budget.deadline).toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  }),
);
</script>
<template>
  <details class="budget" data-testid="run-budget">
    <summary>
      <strong><Timer :size="14" /> Shared limits</strong>
      <span>{{ budget.requests }} / {{ budget.limits.requests }} requests</span>
      <span v-if="budget.children || budget.limits.children"
        >{{ budget.children }} / {{ budget.limits.children }} children</span
      >
      <span v-if="budget.limits.spendUsd != null"
        >${{ budget.reservedUsd }} / ${{ budget.limits.spendUsd }} reserved</span
      >
      <ChevronDown :size="14" />
    </summary>
    <dl>
      <div>
        <dt>{{ budget.depth ? "Shared time" : "Time limit" }}</dt>
        <dd>{{ budget.limits.seconds }}s</dd>
      </div>
      <div v-if="budget.depth && budget.requestLimit && budget.seconds">
        <dt>Child allowance</dt>
        <dd>
          {{ budget.requestLimit }} {{ budget.requestLimit === 1 ? "request" : "requests" }} ·
          {{ budget.seconds }}s
        </dd>
      </div>
      <div>
        <dt>Deadline</dt>
        <dd>
          <time :datetime="budget.deadline" :title="budget.deadline">{{ deadline }}</time>
        </dd>
      </div>
      <div>
        <dt>Concurrency</dt>
        <dd>{{ budget.limits.concurrency }} at once</dd>
      </div>
      <div>
        <dt>Depth</dt>
        <dd>{{ budget.depth }} / {{ budget.limits.depth }}</dd>
      </div>
      <div>
        <dt>Spending cap</dt>
        <dd>{{ budget.limits.spendUsd == null ? "None" : "$" + budget.limits.spendUsd }}</dd>
      </div>
    </dl>
  </details>
</template>
<style scoped>
.budget {
  color: var(--re-color-text-muted);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  margin-block: 7px;
}
summary,
dl,
dl div,
strong {
  display: flex;
  align-items: center;
  gap: 6px;
}
summary {
  gap: 4px 12px;
  flex-wrap: wrap;
  list-style: none;
  cursor: pointer;
}
summary::-webkit-details-marker {
  display: none;
}
details[open] summary > svg {
  transform: rotate(180deg);
}
strong {
  font-weight: 550;
  color: var(--re-color-text);
}
summary svg {
  color: var(--accent);
}
dl {
  padding: 9px 12px;
  margin-top: 5px;
  gap: 3px 14px;
  flex-wrap: wrap;
  border-radius: 9px;
  background: var(--re-color-bg-subtle);
}
dd {
  color: var(--re-color-text);
}
</style>
