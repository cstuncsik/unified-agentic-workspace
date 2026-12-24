import { computed, ref, shallowRef, watch } from "vue";
import { defineStore } from "pinia";
import type { Artifact, ArtifactSummary, Format } from "../types/artifact";
import type { Turn } from "../types/chat";
import { useChatStore } from "./chat";
import * as api from "../api/artifacts";
import { artifactEditor, errorMessage, type ArtifactEditor } from "./artifactEditor";

function suggestFormat(text: string): Format {
  const language = /^[ \t]*(?:`{3,}|~{3,})[ \t]*([\w+-]+)/m.exec(text)?.[1].toLowerCase();
  if (language === "jsx" || language === "tsx" || language === "react") return "react";
  if (language === "html" || language === "mermaid" || language === "svg") return language;
  if (language && language !== "md" && language !== "markdown") return "code";
  if (/^\s*(?:<!doctype html|<html)/i.test(text)) return "html";
  if (/^\s*<svg/i.test(text)) return "svg";
  return "markdown";
}

type Page =
  | { view: "list" }
  | { view: "create"; runId?: string; format: Format; title: string }
  | { view: "editor"; editor: ArtifactEditor; pin?: string };

export const useArtifactsStore = defineStore("artifacts", () => {
  const chat = useChatStore();
  const owner = computed(() => chat.current?.id);
  const page = shallowRef<Page>();
  const list = shallowRef<ArtifactSummary[]>([]);
  const loading = ref(false);
  const error = ref("");
  const links = computed(() => {
    const turns = new Map<
      string,
      { id: string; title: string; revisionId: string; number: number }[]
    >();
    for (const { id, title, links } of list.value) {
      for (const { runId, revisionId, number } of links) {
        const refs = turns.get(runId) ?? [];
        refs.push({ id, title, revisionId, number });
        turns.set(runId, refs);
      }
    }
    return turns;
  });

  // Release source on close. Keep a failed or in-flight writer reachable
  // until it is saved, even if the user changes chats during the write.
  const pending = new Map<string, { editor: ArtifactEditor; flushed: Promise<boolean> }>();
  function cacheKey(doc: Pick<Artifact, "chatId" | "id">) {
    // A fork intentionally preserves the original artifact and revision IDs.
    return JSON.stringify([doc.chatId, doc.id]);
  }
  let request = 0;
  let listing = 0;

  function show(next?: Page) {
    const previous = page.value;
    if (previous?.view === "editor") {
      const editor = previous.editor;
      const id = cacheKey(editor.state.doc);
      const entry = { editor, flushed: editor.flush() };
      pending.set(id, entry);
      void entry.flushed.then((ok) => {
        if (ok && pending.get(id) === entry) pending.delete(id);
      });
    }
    error.value = "";
    loading.value = false;
    page.value = next;
    return ++request;
  }

  function close() {
    show();
  }

  async function refresh() {
    const token = ++listing;
    const id = owner.value;
    if (!id) return;
    try {
      const rows = await api.list(id);
      if (listing !== token) return;
      list.value = rows;
      const active = page.value;
      if (active?.view !== "editor") return;
      const { doc } = active.editor.state;
      const summary = rows.find((item) => item.id === doc.id);
      if (
        summary &&
        (summary.selected !== doc.selected ||
          summary.links.some((link) => !doc.revisions.some((r) => r.id === link.revisionId)))
      ) {
        const updated = await api.load(id, doc.id);
        if (listing === token && page.value === active) active.editor.receive(updated);
      }
    } catch (e) {
      if (listing === token) error.value = errorMessage(e);
    }
  }

  watch(
    owner,
    (next, previous) => {
      // Creating the first artifact adopts the scratch chat's draft.
      if (
        !(next && !previous && loading.value && page.value?.view === "create" && !page.value.runId)
      )
        close();
      listing++;
      list.value = [];
      if (
        chat.current?.turns.some((turn) => turn.status === "completed" || turn.variants.length > 1)
      )
        void refresh();
    },
    { immediate: true, flush: "sync" },
  );

  // Only an explicit revision request can create new versions automatically.
  // Watch terminal snapshots, including fast replies without a partial event.
  watch(
    () => {
      const latest = chat.current?.turns.slice(-1)[0];
      return latest?.status === "completed" && latest.sources.some((s) => s.kind === "artifact")
        ? latest.runId
        : undefined;
    },
    (proposal) => {
      if (proposal) void refresh();
    },
  );

  function browse() {
    show({ view: "list" });
    void refresh();
  }

  function start(turn?: Turn) {
    show({
      view: "create",
      runId: turn?.runId,
      title: Array.from(turn?.prompt.trim().replace(/\s+/g, " ") ?? "")
        .slice(0, 72)
        .join(""),
      format: turn ? suggestFormat(turn.text) : "markdown",
    });
  }

  async function open(task: () => Promise<Artifact>, pin?: string) {
    const token = page.value?.view === "create" ? ++request : show({ view: "list" });
    error.value = "";
    loading.value = true;
    try {
      const doc = await task();
      if (request !== token || owner.value !== doc.chatId) return;
      if (pin && !doc.revisions.some((r) => r.id === pin)) throw "That version is unavailable.";
      const resumed = pending.get(cacheKey(doc))?.editor;
      const editor =
        resumed ??
        artifactEditor(doc, () => {
          if (owner.value === doc.chatId) void refresh();
        });
      if (resumed) resumed.receive(doc);
      show({ view: "editor", editor, pin });
      void refresh();
    } catch (e) {
      if (request === token) error.value = errorMessage(e);
    } finally {
      if (request === token) loading.value = false;
    }
  }

  function select(id: string, pin?: string) {
    const chatId = owner.value;
    if (chatId)
      return open(async () => {
        // A reopened document must include the last coalesced keystroke,
        // even when the user closes and reopens during the first write.
        const writer = pending.get(cacheKey({ chatId, id }));
        if (writer) await writer.flushed;
        return api.load(chatId, id);
      }, pin);
  }

  async function create(title: string, format: Format) {
    const current = page.value;
    if (current?.view !== "create" || loading.value) return;
    loading.value = true;
    const chatId = owner.value ?? (await chat.create(null, false, true));
    if (page.value !== current) return;
    loading.value = false;
    if (chatId && chatId === owner.value)
      await open(() => api.create(chatId, title, format, current.runId));
  }

  async function prepareRestart() {
    if (loading.value || page.value?.view === "create")
      throw "Finish creating or opening the artifact before restarting.";
    const editors = new Set(Array.from(pending.values(), (entry) => entry.editor));
    if (page.value?.view === "editor") editors.add(page.value.editor);
    for (const editor of editors)
      if (!(await editor.flush()))
        throw "Couldn’t save an artifact draft. Check your storage before restarting.";
  }

  return {
    prepareRestart,
    page,
    list,
    links,
    loading,
    error,
    browse,
    start,
    select,
    create,
    close,
  };
});
