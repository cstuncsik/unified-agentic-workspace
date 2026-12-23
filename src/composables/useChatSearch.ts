import { computed, ref, shallowRef, watch } from "vue";
import { searchChats } from "../api/chat";
import { useChatStore } from "../stores/chat";
import type { SearchHit } from "../types/chat";
import { chatPath } from "../utils/chatPath";

// Render every piece as plain text, including the highlighted match.
function highlight(source: string, term: string) {
  const offset = source.toLowerCase().indexOf(term.toLowerCase());
  if (offset < 0) return { before: source, match: "", after: "" };
  return {
    before: source.slice(0, offset),
    match: source.slice(offset, offset + term.length),
    after: source.slice(offset + term.length),
  };
}

export function useChatSearch() {
  const chat = useChatStore();
  const query = ref("");
  const term = computed(() => query.value.trim());
  const hits = shallowRef<SearchHit[]>([]);
  const message = ref("");

  // Ignore late replies, even after Escape. A same-query refresh during
  // streaming keeps the existing buttons mounted so keyboard focus survives.
  watch([term, () => chat.recents], ([text], [previous], onCleanup) => {
    if (text !== previous) hits.value = [];
    if (!text) return;
    if (!hits.value.length) message.value = "Searching…";
    let cancelled = false;
    const timeout = setTimeout(async () => {
      try {
        const results = await searchChats(text);
        if (cancelled) return;
        hits.value = results;
        message.value = results.length ? "" : "No matching chats";
      } catch {
        if (cancelled) return;
        hits.value = [];
        message.value = "Couldn’t search. Try again.";
      }
    }, 120);
    onCleanup(() => {
      cancelled = true;
      clearTimeout(timeout);
    });
  });

  const results = computed(() =>
    hits.value.map((hit) => {
      const ancestors = chatPath(chat.byId, hit.id);
      const item = ancestors.pop();
      const source = hit.runId ? hit.snippet : (item?.preview ?? hit.snippet);
      return {
        hit,
        item,
        path: ancestors.map((c) => c.preview).join(" › "),
        ...highlight(source, term.value),
      };
    }),
  );
  return { query, term, message, results };
}
