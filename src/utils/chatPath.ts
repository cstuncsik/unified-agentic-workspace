import type { RecentChat } from "../types/chat";

export function chatPath(chats: Map<string, RecentChat>, id: string): RecentChat[] {
  const path: RecentChat[] = [];
  let chat = chats.get(id);
  while (chat) {
    path.push(chat);
    chat = chat.parentId ? chats.get(chat.parentId) : undefined;
  }
  return path.reverse();
}
