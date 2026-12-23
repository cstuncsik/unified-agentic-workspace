<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { ArrowUpRight, SquarePen } from "@lucide/vue";
import { providerLabel } from "../stores/providers";
import type { Review } from "../types/chat";

const props = defineProps<{ review: Review }>();
defineEmits<{ cancel: []; approve: [excluded: string[], fresh: boolean] }>();
const dialog = ref<HTMLDialogElement>();
const selected = ref(props.review.history.map(({ id }) => id));
const excluded = computed(() =>
  props.review.history.map(({ id }) => id).filter((id) => !selected.value.includes(id)),
);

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
        <p>{{ review.endpoint }}</p>
      </div>
    </header>
    <div class="re-dialog__body">
      <h3>New message</h3>
      <p class="content">{{ review.prompt }}</p>
      <template v-if="review.history.length">
        <h3>
          Include earlier messages
          <span aria-live="polite">{{ selected.length }} of {{ review.history.length }}</span>
        </h3>
        <p>
          Unchecked messages stay visible here but won’t be sent in this or future replies. A new
          chat sends just your new message.
        </p>
        <label v-for="item in review.history" :key="item.id">
          <input v-model="selected" type="checkbox" :value="item.id" />
          <div>
            <strong>{{ item.role === "user" ? "You" : "Assistant" }}</strong>
            <p class="content">{{ item.content }}</p>
          </div>
        </label>
      </template>
      <p v-else>No earlier messages will be shared.</p>
    </div>
    <footer class="re-dialog__footer">
      <button class="re-button" data-variant="ghost" autofocus @click="$emit('cancel')">
        Cancel
      </button>
      <button class="re-button" data-variant="secondary" @click="$emit('approve', [], true)">
        <SquarePen :size="15" /> Send in new chat
      </button>
      <button class="re-button" data-variant="brand" @click="$emit('approve', excluded, false)">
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
.destination,
h3 {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
h3 {
  font-size: 14px;
  font-weight: 600;
  margin-bottom: 4px;
}
h3 span {
  margin-left: auto;
  color: var(--accent);
  font-weight: 500;
  font-size: 13px;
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
.content {
  white-space: pre-wrap;
  color: var(--re-color-text);
  font-size: 14px;
  line-height: 1.55;
}
.re-dialog__body > .content {
  background: var(--re-color-bg-muted);
  border-radius: 10px;
  padding: 10px 14px;
  margin: 8px 0 20px;
}
label {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  font-size: 13px;
  cursor: pointer;
  padding: 14px 0;
  border-bottom: 1px solid var(--re-color-border);
}
label:last-child {
  padding-bottom: 2px;
  border: none;
}
input {
  accent-color: var(--re-color-accent-600);
  margin-top: 2px;
  width: 16px;
  height: 16px;
  flex: none;
}
input:not(:checked) + div .content {
  color: var(--re-color-text-muted);
  text-decoration: line-through;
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
