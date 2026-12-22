import { Channel, invoke } from "@tauri-apps/api/core";
import type { Chat, RecentChat, Review, Send, Update } from "../types/chat";
import type { Provider } from "../stores/providers";

export const listChats = () => invoke<RecentChat[]>("list_chats");
export const loadChat = (id: string) => invoke<Chat>("load_chat", { id });
export const selectVariant = (id: string, runId: string) =>
  invoke<Chat>("select_variant", { id, runId });
export const reasoningOptions = (provider: Provider, model: string) =>
  invoke<string[]>("reasoning_options", { provider, model });
export const prepareChat = (input: Send) => invoke<Review | null>("prepare_chat", { input });
export const stopChat = (runId: string) => invoke<void>("stop_chat", { runId });

export async function sendChat(
  input: Send,
  review: Review | null,
  excluded: string[],
  update: (chat: Update) => void,
) {
  const onUpdate = new Channel<Update>(update);
  try {
    return await invoke<Chat>("send_chat", { input, review, excluded, onUpdate });
  } finally {
    // A large queued channel payload can arrive after the final command result.
    onUpdate.onmessage = () => {};
  }
}
