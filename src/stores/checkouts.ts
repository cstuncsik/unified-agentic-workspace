import { defineStore } from "pinia";
import { computed, ref, shallowRef } from "vue";
import { workspace, type Checkout } from "../api/checkouts";

export type { Checkout };

// Selection is cached metadata only. Rendering history must not run Git.
export const useCheckouts = defineStore("checkouts", () => {
  const chatId = ref<string | null>(null);
  const active = shallowRef<Checkout>();
  const attached = shallowRef<Checkout[]>([]);
  const choices = computed(() =>
    attached.value.filter((entry) => entry.repository === active.value?.repository),
  );
  let version = 0;

  async function refresh() {
    const ticket = ++version;
    const id = chatId.value;
    if (!id) return;
    try {
      const result = await workspace({ chat: id });
      if (ticket !== version) return;
      attached.value = result.entries.map((e) => e.checkout);
      active.value = attached.value.find((c) => c.id === result.selected);
    } catch {
      if (ticket === version) {
        active.value = undefined;
        attached.value = [];
      }
    }
  }

  function select(id: string | null) {
    if (chatId.value !== id) {
      chatId.value = id;
      active.value = undefined;
      attached.value = [];
    }
    return refresh();
  }

  return { chatId, active, choices, refresh, select };
});
