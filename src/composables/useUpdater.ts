import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { Channel, invoke } from "@tauri-apps/api/core";
import { useChatStore } from "../stores/chat";
import { useArtifactsStore } from "../stores/artifacts";

interface Build {
  version: string;
  channel: string;
  enabled: boolean;
  dataRoot: string;
}
interface Offer {
  version: string;
  notes: string;
}
interface Progress {
  received: number;
  total: number | null;
}

const preference = "uaw.v1.updateChecks";

function optedIn() {
  try {
    return localStorage.getItem(preference);
  } catch {
    return null;
  }
}

export const useUpdater = defineStore("updates", () => {
  const build = ref<Build>();
  const available = ref<Offer>();
  const progress = ref<Progress>();
  const checking = ref(false);
  const installing = ref(false);
  const dismissed = ref(false);
  const message = ref("");
  const error = ref("");
  const automatic = ref(false);
  const busy = computed(() => checking.value || installing.value);

  async function load() {
    try {
      build.value = await invoke<Build>("update_status");
      automatic.value = build.value.enabled && optedIn() === build.value.channel;
    } catch {
      error.value = "Reopen the desktop app to check this build.";
    }
  }

  function setAutomatic(enabled: boolean) {
    if (!build.value?.enabled) return;
    try {
      if (enabled) localStorage.setItem(preference, build.value.channel);
      else localStorage.removeItem(preference);
      automatic.value = enabled;
      error.value = "";
    } catch {
      error.value = "Couldn’t save your preference. Check local storage permissions.";
    }
  }

  async function startup() {
    if (!optedIn()) return;
    await load();
    if (automatic.value) await checkForUpdate();
  }

  async function checkForUpdate() {
    if (busy.value || !build.value?.enabled) return;
    error.value = "";
    message.value = "";
    available.value = undefined;
    checking.value = true;
    try {
      available.value = (await invoke<Offer | null>("check_update")) ?? undefined;
      dismissed.value = false;
      if (!available.value) message.value = "You’re using the latest version on this channel.";
    } catch (e) {
      error.value = typeof e === "string" ? e : "Check your connection and try again.";
    } finally {
      checking.value = false;
    }
  }

  async function installAndRestart() {
    if (busy.value || !available.value) return;
    const version = available.value.version;
    installing.value = true;
    error.value = "";
    message.value = "";
    try {
      await useChatStore().prepareRestart();
      await useArtifactsStore().prepareRestart();
      const channel = new Channel<Progress>();
      channel.onmessage = (event) => {
        if (installing.value) progress.value = event;
      };
      await invoke("install_update", { version, progress: channel });
      message.value = "Restarting UAW…";
    } catch (e) {
      error.value = typeof e === "string" ? e : "Update interrupted. Check for updates again.";
      installing.value = false;
      progress.value = undefined;
    }
  }

  return {
    build,
    automatic,
    available,
    dismissed,
    checking,
    installing,
    busy,
    progress,
    message,
    error,
    load,
    startup,
    setAutomatic,
    checkForUpdate,
    installAndRestart,
  };
});
