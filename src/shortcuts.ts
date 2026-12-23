const mod = navigator.platform.startsWith("Mac") ? "⌘" : "Ctrl+";

export const shortcuts = {
  newChat: { label: "New chat", key: "n" },
  search: { label: "Search chats", key: "k" },
  sidebar: { label: "Toggle sidebar", key: "b" },
  context: { label: "Chat details", key: "." },
  settings: { label: "Settings", key: "," },
} as const;

export type Shortcut = keyof typeof shortcuts;
export const hint = (id: Shortcut) => mod + shortcuts[id].key.toUpperCase();

export function shortcutFor(event: KeyboardEvent) {
  if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey || event.isComposing)
    return;
  return (Object.keys(shortcuts) as Shortcut[]).find(
    (id) => shortcuts[id].key === event.key.toLowerCase(),
  );
}
