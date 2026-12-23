import { invoke } from "@tauri-apps/api/core";
import { defineStore } from "pinia";
import { ref } from "vue";

export const presets = {
  anthropic: { name: "Anthropic", endpoint: "https://api.anthropic.com/v1" },
  openAi: { name: "OpenAI", endpoint: "https://api.openai.com/v1" },
  ollama: { name: "Ollama", endpoint: "http://localhost:11434/v1" },
  lmStudio: { name: "LM Studio", endpoint: "http://localhost:1234/v1" },
  compatible: { name: "OpenAI-compatible", endpoint: "" },
};

export type Provider = keyof typeof presets;
export const providerLabel = (provider: Provider) => presets[provider].name;

export interface Account {
  id: string;
  revision: number;
  name: string;
  provider: Provider;
  endpoint: string;
  hasKey: boolean;
  models: string[];
  manualModels: string[];
}

type AccountInput = Pick<Account, "name" | "provider" | "endpoint" | "manualModels"> & {
  id?: string;
  revision?: number;
  apiKey?: string;
  clearKey: boolean;
  reuseKeyAt?: string;
};

// Keep credentials out of the Pinia state and action arguments.
export function saveAccount(input: AccountInput) {
  return invoke<Account>("save_account", { input });
}

export const useProvidersStore = defineStore("providers", () => {
  const accounts = ref<Account[]>([]);
  const error = ref("");
  const loading = ref(false);
  const refreshing = ref(new Set<string>());

  async function load() {
    if (loading.value) return;
    loading.value = true;
    error.value = "";
    try {
      accounts.value = await invoke<Account[]>("list_accounts");
    } catch {
      error.value = "Couldn’t load provider accounts. Reopen the app and try again.";
    } finally {
      loading.value = false;
    }
  }

  function update(account: Account) {
    const i = accounts.value.findIndex((item) => item.id === account.id);
    if (i === -1) accounts.value.push(account);
    else if (accounts.value[i].revision <= account.revision) accounts.value[i] = account;
  }

  async function refresh({ id, revision }: Account) {
    if (refreshing.value.has(id)) throw new Error("A connection test is already running.");
    refreshing.value.add(id);
    try {
      const next = await invoke<Account>("refresh_models", { id, revision });
      // A stale response must never resurrect a removed account.
      if (accounts.value.some((item) => item.id === id && item.revision === revision)) {
        update(next);
      }
      return next;
    } finally {
      refreshing.value.delete(id);
    }
  }

  async function remove({ id, revision }: Account) {
    await invoke("remove_account", { id, revision });
    accounts.value = accounts.value.filter((item) => item.id !== id);
  }

  return { accounts, loading, error, refreshing, load, update, remove, refresh };
});
