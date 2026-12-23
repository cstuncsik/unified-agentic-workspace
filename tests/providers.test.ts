import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import ProvidersView from "../src/components/ProvidersView.vue";
import { useConfirm } from "../src/composables/useConfirm";
import { useProvidersStore, type Account } from "../src/stores/providers";

enableAutoUnmount(afterEach);

const saved: Account = {
  id: "one",
  name: "Home",
  provider: "ollama",
  endpoint: "http://localhost:11434/v1",
  revision: 1,
  hasKey: false,
  models: ["a", "b"],
  manualModels: ["a", "b"],
};

beforeEach(() => setActivePinia(createPinia()));
afterEach(() => {
  clearMocks();
  useConfirm().settle(false);
});

it("switches presets without carrying credentials and saves manual models without a network call", async () => {
  const ipc = vi.fn(async () => saved);
  mockIPC(ipc);
  const panel = mount(ProvidersView);
  await panel.get('[data-testid="add-account"]').trigger("click");
  await panel.get('[data-testid="account-key"]').setValue("secret");
  await panel.get("select").setValue("ollama");
  expect(panel.get('input[type="password"]').element).toHaveProperty("value", "");
  expect(panel.get('input[type="url"]').element).toHaveProperty("value", saved.endpoint);
  await panel.get('[data-testid="account-name"]').setValue(saved.name);
  await panel.get('[data-testid="account-models"]').setValue("a, b, a");
  await panel.get("form").trigger("submit");
  await flushPromises();
  expect(ipc).toHaveBeenCalledOnce();
  expect(ipc).toHaveBeenCalledWith("save_account", {
    input: expect.objectContaining({
      manualModels: ["a", "b"],
      apiKey: undefined,
      provider: "ollama",
    }),
  });
  expect(panel.text()).toContain("2 models");
});

it("requires approval for the exact new endpoint before reusing a key", async () => {
  const providers = useProvidersStore();
  providers.update({ ...saved, hasKey: true });
  const ipc = vi.fn(async () => ({ ...saved, revision: 2 }));
  mockIPC(ipc);
  const panel = mount(ProvidersView);
  const confirmation = useConfirm();
  await panel.get('[data-testid="edit-account"]').trigger("click");
  const next = "https://other.example/v1";
  await panel.get('input[type="url"]').setValue(next);
  await panel.get("form").trigger("submit");
  expect(confirmation.message.value).toContain(saved.endpoint);
  expect(confirmation.message.value).toContain(next);
  confirmation.settle(false);
  await flushPromises();
  expect(ipc).not.toHaveBeenCalled();
  await panel.get("form").trigger("submit");
  confirmation.settle(true);
  await flushPromises();
  expect(ipc).toHaveBeenCalledWith("save_account", {
    input: expect.objectContaining({ id: "one", revision: 1, reuseKeyAt: next }),
  });
});

it("clears a rejected key while retaining the form and keeping Pinia free of credentials", async () => {
  mockIPC(async () => {
    throw "Unlock your OS keychain.";
  });
  const providers = useProvidersStore();
  const panel = mount(ProvidersView);
  await panel.get('[data-testid="add-account"]').trigger("click");
  await panel.get('[data-testid="account-name"]').setValue("Work");
  expect(panel.get('[data-testid="save-account"]').attributes("disabled")).toBeDefined();
  await panel.get('input[type="password"]').setValue("secret");
  await panel.get("form").trigger("submit");
  await flushPromises();
  expect(panel.get('[role="alert"]').text()).toContain("Unlock");
  expect(panel.get('[data-testid="account-name"]').element).toHaveProperty("value", "Work");
  expect(panel.get('input[type="password"]').element).toHaveProperty("value", "");
  expect(JSON.stringify(providers.$state)).not.toContain("secret");
});

it("tests the requested revision and does not let a late refresh overwrite a changed account", async () => {
  const providers = useProvidersStore();
  providers.update(saved);
  let complete!: (account: Account) => void;
  const ipc = vi.fn(() => new Promise<Account>((resolve) => (complete = resolve)));
  mockIPC(ipc);
  const request = providers.refresh(saved);
  expect(ipc).toHaveBeenCalledWith("refresh_models", { id: saved.id, revision: 1 });
  providers.update({ ...saved, revision: 2, endpoint: "https://new.example/v1", models: [] });
  complete({ ...saved, models: ["late"] });
  await request;
  expect(providers.accounts[0].models).toEqual([]);
  expect(providers.refreshing.size).toBe(0);
});
