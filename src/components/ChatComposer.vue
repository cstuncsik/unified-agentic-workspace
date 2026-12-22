<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref } from "vue";
import { ArrowUp, CodeXml, Feather, Lightbulb, ListChecks, PenLine, Telescope } from "@lucide/vue";
import { enhanceAutosize } from "@relements/core/behaviors/autosize";

const draft = defineModel<string>({ required: true });
const input = ref<HTMLTextAreaElement>();
const starters = [
  { label: "Brainstorm", icon: Lightbulb, text: "Help me brainstorm ideas for ", color: "amber" },
  { label: "Write", icon: PenLine, text: "Help me write ", color: "blue" },
  { label: "Plan", icon: ListChecks, text: "Create a step-by-step plan for ", color: "green" },
  { label: "Learn", icon: Telescope, text: "Help me understand ", color: "purple" },
  { label: "Code", icon: CodeXml, text: "Help me write code to ", color: "coral" },
];

let autosize: ReturnType<typeof enhanceAutosize> | undefined;
onMounted(() => {
  autosize = enhanceAutosize(input.value);
});
onUnmounted(() => autosize?.destroy());

function focus() {
  // Programmatic draft resets do not fire an input event for the autosize fallback.
  if (!draft.value) input.value?.style.removeProperty("height");
  input.value?.focus();
}

async function start(text: string) {
  if (draft.value) return;
  draft.value = text;
  await nextTick();
  focus();
}
defineExpose({ focus });
</script>

<template>
  <div class="welcome">
    <h1><img src="/uaw.svg" width="46" height="46" alt="" />What’s on your mind?</h1>
    <div class="composer">
      <textarea
        ref="input"
        v-model="draft"
        class="re-textarea"
        data-autosize
        rows="2"
        aria-label="Message"
        aria-describedby="draft-notice"
        placeholder="Write a message…"
      />
      <div class="actions">
        <span id="draft-notice" title="Sending messages will be available in UAW 0.3">
          <Feather :size="16" /> Draft only
        </span>
        <button class="re-button send" data-variant="brand" disabled aria-label="Send message">
          <ArrowUp :size="19" />
        </button>
      </div>
    </div>
    <div v-if="!draft" class="starters" role="group" aria-label="Start a draft">
      <button
        v-for="item in starters"
        :key="item.label"
        class="re-button"
        data-variant="secondary"
        @click="start(item.text)"
      >
        <component :is="item.icon" :size="16" :class="item.color" />{{ item.label }}
      </button>
    </div>
    <p v-else class="note">Your draft clears when you close this window.</p>
  </div>
</template>

<style scoped>
.welcome {
  width: min(100%, 680px);
  margin: auto;
  padding: 24px 0 calc(76px + 6vh);
}
h1 {
  font-family: "Newsreader Variable", Georgia, serif;
  font-size: clamp(2rem, 6cqi, 2.9rem);
  font-weight: 460;
  line-height: 1.12;
  letter-spacing: -0.04em;
  text-align: center;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 0.37em;
  margin-bottom: 28px;
}
h1 img {
  width: 1.05em;
  height: 1.05em;
  margin-top: -0.13em;
}
.composer {
  background: var(--re-color-surface);
  border: 1px solid var(--re-color-border-strong);
  border-radius: 21px;
  padding: 18px 14px 13px;
  box-shadow:
    0 1px 3px #090a1410,
    0 8px 28px #090a140b;
  transition: border-color 0.15s;
}
.composer:focus-within {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--active);
}
.re-textarea {
  --re-autosize-max-block-size: min(32vh, 255px);
  min-block-size: 60px;
  width: 100%;
  padding: 0 6px;
  display: block;
  font-size: 16px;
  line-height: 1.55;
  resize: none;
  border: none;
  box-shadow: none;
  background: transparent;
  outline: none;
}
.re-textarea::placeholder {
  color: var(--re-color-text-subtle);
  opacity: 1;
}
.actions,
.actions span,
.starters {
  display: flex;
  align-items: center;
  gap: 8px;
}
.actions {
  justify-content: space-between;
  margin: 9px 0 0 6px;
  color: var(--re-color-text-muted);
  font-size: 13px;
}
.send {
  border-radius: 12px;
  padding: 0;
  width: 36px;
  height: 36px;
}
.send svg {
  stroke-width: 2.3;
}
.starters,
.note {
  margin: 19px auto 0;
  justify-content: center;
  flex-wrap: wrap;
}
.starters button {
  font-size: 13px;
  background: transparent;
  color: color-mix(in srgb, var(--re-color-text) 85%, transparent);
  padding: 0 13px;
  height: 35px;
  border-radius: 20px;
  border-color: var(--re-color-border);
  font-weight: 450;
  gap: 7px;
}
.starters button:hover {
  background: var(--re-color-bg-muted);
  border-color: var(--re-color-border-strong);
}
.note {
  text-align: center;
  font-size: 13px;
  line-height: 1.5;
  padding-top: 7px;
  min-height: 35px;
  color: var(--re-color-text-muted);
}
.amber {
  color: light-dark(#ae6b02, #e8b362);
}
.blue {
  color: light-dark(#3774cd, #7caeff);
}
.green {
  color: light-dark(#12806a, #6dccaf);
}
.purple {
  color: light-dark(#8453cd, #b59aff);
}
.coral {
  color: light-dark(#c74a54, #fc909b);
}
@container (width < 490px) {
  .starters {
    max-width: 342px;
  }
}
@container (width < 420px) {
  h1 {
    font-size: 7.4cqi;
  }
  .welcome {
    padding-bottom: 50px;
  }
}
</style>
