<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, useId } from "vue";
import { GitMerge, GitPullRequest, GitPullRequestClosed, GitPullRequestDraft } from "@lucide/vue";
import { useGithub } from "../../stores/github";
import PullDetails from "./PullDetails.vue";

const props = defineProps<{ chatId: string; checkoutId: string }>();
const github = useGithub();
const row = computed(() => github.rows[props.chatId]);
const pull = computed(() => row.value?.pull);
const icons = {
  draft: GitPullRequestDraft,
  open: GitPullRequest,
  merged: GitMerge,
  closed: GitPullRequestClosed,
};
const badge = ref<HTMLElement>();
const position = ref<{ left: string; top: string }>();
const description = useId();
let observer: IntersectionObserver | undefined;
let stop: (() => void) | undefined;

function visibility(visible: boolean) {
  if (visible) stop ??= github.observe(props.chatId, props.checkoutId);
  else {
    stop?.();
    stop = undefined;
    hide();
  }
}
onMounted(() => {
  const parent = badge.value?.parentElement;
  if (!parent || !window.IntersectionObserver) return visibility(true);
  observer = new IntersectionObserver(([entry]) => visibility(entry.isIntersecting));
  observer.observe(parent);
});
onUnmounted(() => {
  observer?.disconnect();
  visibility(false);
});

function show() {
  const rect = badge.value?.getBoundingClientRect();
  if (!rect) return;
  position.value = {
    left: Math.max(10, Math.min(window.innerWidth - 310, rect.right + 8)) + "px",
    top: Math.max(10, Math.min(window.innerHeight - 355, rect.top - 18)) + "px",
  };
}
function hide() {
  position.value = undefined;
}
</script>

<template>
  <span ref="badge" class="wrap">
    <button
      v-if="pull"
      class="re-button icon"
      data-variant="ghost"
      :aria-label="`Open ${pull.state} pull request #${pull.number} · ${pull.title}`"
      data-testid="pr-badge"
      :data-state="pull.state"
      :aria-describedby="position ? description : undefined"
      @click="github.open(chatId)"
      @mouseenter="show"
      @mouseleave="hide"
      @focus="show"
      @blur="hide"
      @keydown.esc.stop="hide"
    >
      <component :is="icons[pull.state]" :size="17" />
      <i v-if="row.errors.pull || row.errors.checks || row.errors.reviews" />
    </button>
    <Teleport to="body">
      <div
        v-if="position && pull"
        :id="description"
        role="tooltip"
        class="popover"
        :style="position"
      >
        <PullDetails :chat-id="chatId" />
      </div>
    </Teleport>
  </span>
</template>

<style scoped>
.wrap {
  display: inline-flex;
}
.wrap:empty {
  display: none;
}
.wrap button.icon {
  position: relative;
  width: 25px;
  height: 27px;
}
.wrap button.icon[data-state="merged"] {
  color: light-dark(#7841ac, #d1a6ff);
}
.wrap button.icon[data-state="closed"] {
  color: var(--re-color-danger-text);
}
.wrap button.icon[data-state="open"] {
  color: light-dark(#197146, #64d098);
}
i {
  position: absolute;
  top: 1px;
  right: 1px;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: light-dark(#a85404, #ffc878);
}
.popover {
  position: fixed;
  z-index: 50;
  width: min(300px, calc(100vw - 20px));
  max-height: calc(100vh - 20px);
  overflow: auto;
  padding: 14px;
  pointer-events: none;
  border: 1px solid var(--re-color-border);
  border-radius: 14px;
  background: var(--re-color-surface);
  box-shadow:
    0 12px 36px #0002,
    0 2px 8px #0001;
}
</style>
