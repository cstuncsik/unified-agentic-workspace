<script setup lang="ts">
import { onMounted } from "vue";
import { RefreshCw, FolderOpen, ShieldCheck } from "@lucide/vue";
import { useUpdater } from "../composables/useUpdater";

defineProps<{ unsaved: boolean }>();
const updates = useUpdater();
const bytes = (value: number) =>
  (value / 1048576).toLocaleString(undefined, { maximumFractionDigits: 1 });
onMounted(() => {
  if (!updates.build) void updates.load();
});
</script>

<template>
  <section aria-label="Software updates">
    <template v-if="updates.build">
      <div class="row">
        <h3>UAW {{ updates.build.version }}</h3>
        <span class="channel">{{ updates.build.channel }}</span>
      </div>
      <template v-if="updates.build.enabled">
        <label>
          <input
            type="checkbox"
            :checked="updates.automatic"
            :disabled="updates.busy"
            @change="updates.setAutomatic(($event.target as HTMLInputElement).checked)"
          />
          Check for updates when UAW opens
        </label>
        <p>
          Checks contact GitHub for this channel. No chats or credentials are sent. You choose when
          to install.
        </p>
        <div v-if="updates.available" class="offer">
          <h4>What’s new in {{ updates.available.version }}</h4>
          <pre tabindex="0" aria-label="Release notes">{{ updates.available.notes }}</pre>
          <p v-if="unsaved">Save your changes in General before restarting.</p>
          <p v-else>
            Back up your profile first. Finish any running work and review pending approvals. UAW
            will restart after installation.
          </p>
        </div>
        <div class="row">
          <button
            class="re-button"
            data-variant="secondary"
            :disabled="updates.busy"
            data-testid="check-update"
            @click="updates.checkForUpdate"
          >
            <RefreshCw :size="15" /> Check for updates
          </button>
          <button
            v-if="updates.available"
            class="re-button"
            data-variant="brand"
            :disabled="updates.busy || unsaved"
            data-testid="install-update"
            @click="updates.installAndRestart"
          >
            Install and restart
          </button>
        </div>
        <progress
          v-if="updates.progress"
          aria-label="Download progress"
          :max="updates.progress.total ?? undefined"
          :value="updates.progress.total ? updates.progress.received : undefined"
        />
      </template>
      <section
        v-else
        class="offline"
        tabindex="0"
        aria-labelledby="updates-off"
        aria-describedby="updates-off-help"
      >
        <h4 id="updates-off"><ShieldCheck :size="17" /> Update checks are off for this build</h4>
        <p id="updates-off-help">
          This copy has no active feed. It won’t contact an update server or install a new version.
          Use a verified installer to upgrade.
        </p>
      </section>
    </template>
    <p role="status">
      <template v-if="updates.checking">Checking for updates…</template>
      <template v-else-if="updates.message">{{ updates.message }}</template>
      <template v-else-if="updates.installing">
        <template v-if="!updates.progress">Preparing to update…</template>
        <template v-else-if="updates.progress.received === updates.progress.total"
          >Verifying and installing…</template
        >
        <template v-else>Downloading · {{ bytes(updates.progress.received) }} MiB</template>
      </template>
    </p>
    <p v-if="updates.error" role="alert">{{ updates.error }}</p>
    <div v-if="updates.build" class="profile">
      <h4><FolderOpen :size="17" /> Find your data</h4>
      <p>
        Open this folder in your file manager. Earlier UAW files stay here. Your current profile
        lives in the <strong>v1</strong> subfolder.
      </p>
      <code>{{ updates.build.dataRoot }}</code>
      <p>
        Before copying it, pause schedules, wait for workers to finish and quit UAW. Back up
        external checkouts separately. Credentials stay in your OS credential store.
      </p>
    </div>
  </section>
</template>

<style scoped>
section {
  display: grid;
  gap: 14px;
  font-size: 14px;
  overflow-wrap: anywhere;
}
.row,
h4,
label {
  display: flex;
  gap: 9px;
  align-items: center;
}
.row {
  flex-wrap: wrap;
}
h3 {
  font-size: 18px;
  letter-spacing: -0.02em;
}
h4,
label {
  font-weight: 590;
}
svg {
  flex: none;
  color: var(--accent);
}
.channel {
  font-size: 13px;
  padding: 2px 9px;
  border-radius: 20px;
  color: var(--accent);
  background: var(--active);
  text-transform: capitalize;
}
.offline,
.offer {
  display: grid;
  gap: 7px;
  padding: 14px;
  background: var(--re-color-bg-subtle);
  border-radius: 12px;
}
p {
  color: var(--re-color-text-muted);
  line-height: 1.55;
  font-size: 13px;
}
p:empty {
  display: none;
}
.profile {
  display: grid;
  gap: 9px;
  border-top: 1px solid var(--re-color-border);
  padding-top: 16px;
}
code,
pre {
  padding: 9px 12px;
  border: 1px solid var(--re-color-border);
  border-radius: 8px;
  user-select: text;
  font-size: 13px;
}
pre {
  font-family: inherit;
  white-space: pre-wrap;
  max-height: 10rem;
  overflow: auto;
}
progress {
  width: 100%;
  accent-color: var(--accent);
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
</style>
