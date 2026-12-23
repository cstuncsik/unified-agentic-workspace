import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  Chat,
  ChatChange,
  Draft,
  RecentChat,
  Review,
  SearchHit,
  Send,
  Update,
} from "../types/chat";
import type { Provider } from "../stores/providers";

export const listChats = () => invoke<RecentChat[]>("list_chats");
export const searchChats = (query: string) => invoke<SearchHit[]>("search_chats", { query });
export const selectChat = (id: string | null) => invoke<void>("select_chat", { id });
export const updateChat = (id: string, change: ChatChange) =>
  invoke<void>("update_chat", { id, change });
export const branchChat = (id: string, point: string | null) =>
  invoke<string>("branch_chat", { id, point });
export const newDraft = () => invoke<Draft>("new_draft");
export const saveDraft = (id: string | null, draft: Draft) =>
  invoke<void>("save_draft", { id, draft });
export const loadChat = (id: string) => invoke<Chat>("load_chat", { id });
export const selectVariant = (id: string, runId: string) =>
  invoke<Chat>("select_variant", { id, runId });
export const reasoningOptions = (provider: Provider, model: string) =>
  invoke<string[]>("reasoning_options", { provider, model });
export const inspectChat = (input: Send) => invoke<Review>("inspect_chat", { input });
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
