<script setup lang="ts">
import { onMounted, ref } from "vue";
import { GitPullRequest, CircleCheck } from "@lucide/vue";
import { useGithub } from "../../stores/github";

const github = useGithub();
const token = ref("");
const busy = ref(false);
onMounted(github.load);

async function submit() {
  if (busy.value) return;
  busy.value = true;
  const value = token.value.trim();
  token.value = "";
  await github.configure(value || undefined);
  busy.value = false;
}
</script>

<template>
  <section class="github" aria-label="GitHub connection">
    <h3><GitPullRequest :size="17" /> GitHub.com</h3>
    <p>
      UAW sends repository names and branches from visible chats to GitHub to find pull requests. It
      caches titles, review summaries and check results on this device.
    </p>
    <form @submit.prevent="submit">
      <strong v-if="github.login"
        ><CircleCheck :size="16" /> Connected as {{ github.login }}</strong
      >
      <input
        v-else
        v-model="token"
        type="password"
        aria-label="GitHub token"
        placeholder="Personal access token"
        autocomplete="off"
        spellcheck="false"
        class="re-input"
        :disabled="busy"
        maxlength="4096"
        required
      />
      <button
        class="re-button"
        :data-variant="github.login ? 'secondary' : 'brand'"
        data-size="sm"
        :disabled="busy || (!github.login && !token.trim())"
      >
        {{ busy ? "Please wait…" : github.login ? "Disconnect GitHub" : "Connect GitHub" }}
      </button>
    </form>
    <p v-if="github.error" role="alert">{{ github.error }}</p>
    <p v-if="!github.login">
      Use a token with read access to pull requests and checks. Your OS keychain stores the token.
    </p>
    <p v-else>
      Disconnecting removes the token and cached details. Your pull request links stay in place.
    </p>
  </section>
</template>

<style scoped>
.github {
  display: grid;
  gap: 9px;
  font-size: 13px;
  overflow-wrap: anywhere;
}
h3,
strong,
form {
  display: flex;
  align-items: center;
  gap: 8px;
}
h3 {
  font-weight: 600;
  font-size: 14px;
}
p {
  color: var(--re-color-text-muted);
}
strong {
  font-weight: 550;
}
strong svg {
  color: light-dark(#20734a, #67d89e);
}
form {
  margin-top: 4px;
  justify-content: space-between;
  flex-wrap: wrap;
}
input {
  min-width: 0;
  flex: 1 1 190px;
  background: var(--re-color-surface);
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
</style>
