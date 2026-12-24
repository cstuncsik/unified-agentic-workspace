import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { nextTick, onMounted, onUnmounted, ref } from "vue";
import { setQuickChat } from "../api/desktop";

// Never mount a second conversation, reinitialize chat, or replay a send.
export function useQuickChat(focus: () => void, failed: (message: string) => void) {
  const quick = ref(false);
  const resizing = ref(false);
  let unsubscribe: Promise<() => void> | undefined;

  async function showQuickChat(open: boolean) {
    if (resizing.value || document.querySelector("dialog[open]")) return;
    if (quick.value !== open) {
      resizing.value = true;
      try {
        await setQuickChat(open);
        quick.value = open;
        await nextTick();
      } catch (e) {
        failed(typeof e === "string" ? e : "Couldn’t switch window size. Try again.");
      } finally {
        resizing.value = false;
      }
    }
    focus();
  }

  onMounted(() => {
    if (isTauri()) {
      unsubscribe = listen("uaw-quick-chat", () => void showQuickChat(true));
      void unsubscribe.catch(() => failed("Couldn’t listen for shortcuts. Reopen UAW."));
    }
  });
  onUnmounted(
    () =>
      void unsubscribe?.then(
        (off) => off(),
        () => {},
      ),
  );
  return { quick, resizing, showQuickChat };
}
