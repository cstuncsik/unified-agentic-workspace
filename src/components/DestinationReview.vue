<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { ArrowUpRight, SquarePen } from "@lucide/vue";
import { providerLabel } from "../stores/providers";
import ContextList from "./ContextList.vue";
import { budget } from "../utils/context";
import type { Review } from "../types/chat";

const props = defineProps<{ review: Review; fresh?: boolean }>();
defineEmits<{ cancel: []; approve: [excluded: string[], fresh: boolean] }>();
const dialog = ref<HTMLDialogElement>();
const excluded = ref<string[]>([]);
const blocked = computed(() => budget(props.review, excluded.value).blocked);

onMounted(() => dialog.value?.showModal());
</script>

<template>
  <dialog
    ref="dialog"
    class="re-dialog"
    aria-labelledby="review-title"
    aria-describedby="review-destination"
    data-testid="destination-review"
    @cancel.prevent="$emit('cancel')"
  >
    <header class="re-dialog__header">
      <h2 id="review-title">Review before sending</h2>
      <div id="review-destination">
        <div class="destination">
          <ArrowUpRight :size="18" />
          <strong>{{ review.accountName }}</strong>
          <span>{{ providerLabel(review.provider) }} · {{ review.model }}</span>
          <span v-if="review.reasoning">· {{ review.reasoning }} reasoning</span>
        </div>
        <p>
          {{ review.endpoint
          }}<span v-if="review.projectName"> · Project · {{ review.projectName }}</span>
        </p>
      </div>
    </header>
    <div class="re-dialog__body">
      <ContextList :review="review" v-model:excluded="excluded" editable />
    </div>
    <footer class="re-dialog__footer">
      <button class="re-button" data-variant="ghost" autofocus @click="$emit('cancel')">
        Cancel
      </button>
      <button
        v-if="!fresh"
        class="re-button"
        data-variant="secondary"
        @click="$emit('approve', [], true)"
      >
        <SquarePen :size="15" /> Send in new chat
      </button>
      <button
        class="re-button"
        data-variant="brand"
        :disabled="blocked"
        @click="$emit('approve', excluded, false)"
      >
        Send selected
      </button>
    </footer>
  </dialog>
</template>

<style scoped>
.re-dialog {
  width: min(92vw, 620px);
  max-block-size: 90vh;
  margin: auto;
  border-radius: 18px;
  background: var(--re-color-bg);
  overflow-wrap: anywhere;
}
header,
footer,
.re-dialog__body {
  padding: 18px 24px;
}
header {
  display: block;
  overflow-y: auto;
  max-height: 32vh;
  flex-shrink: 0;
}
h2 {
  font-size: 20px;
  letter-spacing: -0.035em;
  font-weight: 620;
  margin-bottom: 12px;
}
.destination {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.destination svg {
  color: var(--accent);
}
.destination span,
p {
  color: var(--re-color-text-muted);
  font-size: 13px;
}
#review-destination p {
  padding: 2px 0 0 24px;
}
footer {
  flex-wrap: wrap;
}
footer button:first-child {
  margin-right: auto;
}
@media (max-width: 560px) {
  header,
  footer,
  .re-dialog__body {
    padding: 14px;
  }
  footer {
    gap: 5px;
  }
  footer button {
    font-size: 13px;
    padding-inline: 10px;
  }
  footer svg {
    display: none;
  }
}
</style>
