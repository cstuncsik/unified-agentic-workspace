import { shallowReactive } from "vue";
import * as api from "../api/artifacts";
import type { Artifact, Revision } from "../types/artifact";
import { draftWriter } from "./draftWriter";

export function errorMessage(e: unknown) {
  return typeof e === "string" ? e : "Couldn’t access the artifact. Check storage and try again.";
}

function revision(doc: Artifact, id: string) {
  return doc.revisions.find((r) => r.id === id)!;
}

// A buffer always knows which immutable source it was edited from. Neither
// receiving another version nor switching panels may rebase those edits.
export function artifactEditor(initial: Artifact, updated: () => void) {
  const { chatId, id } = initial;
  const state = shallowReactive({
    doc: initial,
    base: revision(initial, initial.draftBase ?? initial.selected),
    source: initial.draft ?? revision(initial, initial.selected).source,
    writing: false,
    saving: false,
    draftError: "",
    error: "",
    notice: "",
  });

  function target() {
    return { chatId, id, base: state.base.id, draftVersion: state.doc.draftVersion };
  }

  const writer = draftWriter<{ source: string | null }>(
    async ({ source }) => {
      const draftVersion = await api.writeDraft(target(), source);
      state.doc = {
        ...state.doc,
        draftVersion,
        draft: source,
        draftBase: source === null ? null : state.base.id,
      };
      state.draftError = "";
    },
    (error) => (state.draftError = errorMessage(error)),
  );

  function edit(source: string) {
    if (state.saving) return;
    state.notice = "";
    state.source = source;
    state.writing = true;
    writer.queue({ source: source === state.base.source ? null : source });
    void writer.flush().then(() => (state.writing = false));
  }

  function reset(doc: Artifact) {
    state.doc = doc;
    state.base = revision(doc, doc.draftBase ?? doc.selected);
    state.source = doc.draft ?? state.base.source;
    state.draftError = "";
  }

  let publication: Promise<Revision | undefined> | undefined;
  function commit(restoreId?: string) {
    if (state.saving) return;
    publication = publish(restoreId);
    return publication;
  }

  async function publish(restoreId?: string) {
    const { selected } = state.doc;
    state.saving = true;
    state.error = state.notice = "";
    try {
      // A rejected draft CAS mustn't lose this buffer. Saving a version
      // still commits it as a separate proposal, preserving the other draft.
      const flushed = await writer.flush();
      if (restoreId && !flushed) return;
      const doc = restoreId
        ? await api.restore({ ...state.doc, selected }, restoreId)
        : await api.save(target(), state.source);
      writer.clear();
      reset(doc);
      updated();
      const newest = doc.revisions[doc.revisions.length - 1];
      state.notice = newest.conflict
        ? "Saved separately. Review both versions before choosing."
        : restoreId
          ? `Restored as v${newest.number}.`
          : `Saved v${newest.number}.`;
      return newest;
    } catch (error) {
      state.error = errorMessage(error);
    } finally {
      state.saving = false;
      publication = undefined;
    }
  }

  async function flush() {
    if (publication) await publication;
    return writer.flush();
  }

  function receive(doc: Artifact) {
    if (doc.revisions.length <= state.doc.revisions.length) return;
    if (
      state.saving ||
      state.writing ||
      state.source !== state.base.source ||
      state.doc.draftVersion > doc.draftVersion
    ) {
      // Preserve this writer's compare-and-swap token, even if another
      // process has changed the draft during the model request.
      state.doc = { ...state.doc, revisions: doc.revisions, selected: doc.selected };
    } else reset(doc);
  }

  return { state, edit, commit, receive, flush };
}

export type ArtifactEditor = ReturnType<typeof artifactEditor>;
