import type { RecentChat, Turn } from "../types/chat";

import type { Activity } from "../types/tools";

export type State = Turn["status"] | Activity;

export interface ChatRow {
  chat: RecentChat;
  depth: number;
  branch: boolean;
  activity: State[];
}

export function shortcut(chat: RecentChat): ChatRow {
  return {
    chat,
    depth: 0,
    branch: false,
    activity: chat.activity
      ? [chat.activity]
      : chat.status && chat.status !== "completed"
        ? [chat.status]
        : [],
  };
}

// Insert an entire path on first encounter, so the newest descendant moves
// its group to the top. A hidden archived parent never hides its children.
export function visibleTree(recents: RecentChat[], byId: Map<string, RecentChat>): ChatRow[] {
  const roots: RecentChat[] = [];
  const children = new Map<string, RecentChat[]>();
  const placed = new Set<string>();
  for (let chat of recents) {
    while (!chat.archived && !placed.has(chat.id)) {
      placed.add(chat.id);
      const parent = chat.parentId && byId.get(chat.parentId);
      if (!parent || parent.archived) {
        roots.push(chat);
        break;
      }
      const siblings = children.get(parent.id) ?? [];
      siblings.push(chat);
      children.set(parent.id, siblings);
      chat = parent;
    }
  }

  // Walk iteratively, routing hidden activity to the nearest visible row.
  const rows: ChatRow[] = [];
  const stack = roots
    .reverse()
    .map((chat) => ({ chat, depth: 0, hiddenBy: null as ChatRow | null }));
  while (stack.length) {
    const { chat, depth, hiddenBy } = stack.pop()!;
    const branch = children.get(chat.id) ?? [];
    const row = hiddenBy ?? { ...shortcut(chat), depth, branch: branch.length > 0 };
    if (!hiddenBy) rows.push(row);
    else if (chat.status) hiddenBy.activity.push(chat.activity ?? chat.status);
    for (let i = branch.length - 1; i >= 0; i--) {
      stack.push({
        chat: branch[i],
        depth: depth + 1,
        hiddenBy: hiddenBy ?? (chat.expanded ? null : row),
      });
    }
  }
  return rows;
}
