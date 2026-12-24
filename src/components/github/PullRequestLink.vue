<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { GitPullRequest, RefreshCw, ExternalLink } from "@lucide/vue";
import { useGithub } from "../../stores/github";
import PullDetails from "./PullDetails.vue";

const props = defineProps<{ chatId: string; checkoutId: string }>();
const github = useGithub();
const url = ref("");
const manual = ref(false);
watch(
  () => [props.chatId, props.checkoutId] as const,
  ([chat, checkout], _, onCleanup) => {
    url.value = "";
    manual.value = false;
    onCleanup(github.observe(chat, checkout));
  },
  { immediate: true },
);
const row = computed(() => github.rows[props.chatId]);
async function link() {
  if (url.value.trim() && (await github.refresh(props.chatId, undefined, url.value.trim()))) {
    url.value = "";
    manual.value = false;
  }
}
</script>

<template>
  <section v-if="github.login && row" aria-label="GitHub pull request" class="pr">
    <header>
      <GitPullRequest :size="15" /> Pull request
      <button
        aria-label="Refresh pull request"
        class="re-button icon"
        data-variant="ghost"
        title="Refresh pull request"
        :disabled="row.busy"
        @click="github.refresh(chatId)"
      >
        <RefreshCw :size="14" />
      </button>
    </header>
    <PullDetails v-if="row.pull" :chat-id="chatId" interactive />
    <p v-else role="status">{{ row.busy ? "Checking GitHub…" : row.errors.pull }}</p>
    <footer>
      <button
        v-if="row.pull"
        class="re-button"
        data-size="sm"
        data-variant="secondary"
        @click="github.open(chatId)"
      >
        Open #{{ row.pull.number }} <ExternalLink :size="13" />
      </button>
      <button
        class="re-button"
        data-variant="ghost"
        data-size="sm"
        :aria-expanded="manual"
        @click="manual = !manual"
      >
        {{ manual ? "Cancel" : row.pull ? "Change link" : "Link manually" }}
      </button>
    </footer>
    <form v-if="manual" @submit.prevent="link">
      <input
        v-model="url"
        class="re-input"
        aria-label="Pull request URL"
        placeholder="https://github.com/…/pull/42"
        type="url"
        spellcheck="false"
        required
        autocomplete="off"
      />
      <button
        class="re-button"
        data-size="sm"
        data-variant="brand"
        :disabled="!url.trim() || row.busy"
      >
        Link
      </button>
      <p v-if="row.errors.link" role="alert">{{ row.errors.link }}</p>
    </form>
  </section>
</template>

<style scoped>
.pr {
  font-size: 12px;
  display: grid;
  gap: 9px;
  border-top: 1px solid var(--re-color-border);
  padding-top: 10px;
  overflow-wrap: anywhere;
}
header,
footer,
form {
  display: flex;
  gap: 6px;
  align-items: center;
  flex-wrap: wrap;
}
header {
  font-weight: 600;
  font-size: 13px;
}
header svg {
  color: var(--accent);
}
header button.icon {
  margin-left: auto;
  width: 25px;
  height: 25px;
}
p {
  color: var(--re-color-text-muted);
}
footer button {
  font-size: 12px;
}
input {
  min-width: 0;
  flex: 1 1 140px;
  font-size: 12px;
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
</style>
