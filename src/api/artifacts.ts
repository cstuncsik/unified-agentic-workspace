import { invoke } from "@tauri-apps/api/core";
import type { Artifact, ArtifactSummary, Format } from "../types/artifact";

interface Owner {
  chatId: string;
  id: string;
}

interface Base extends Owner {
  base: string;
  draftVersion: number;
}

export const list = (chatId: string) => invoke<ArtifactSummary[]>("list_documents", { chatId });

export const load = (chatId: string, id: string) =>
  invoke<Artifact>("load_document", { chatId, id });

export const create = (chatId: string, title: string, format: Format, runId?: string) =>
  invoke<Artifact>("create_document", { chatId, title, format, runId });

export const writeDraft = (target: Base, source: string | null) =>
  invoke<number>("save_document_draft", { ...target, source });

export const save = (target: Base, source: string) =>
  invoke<Artifact>("save_document", { ...target, source });

export const restore = ({ chatId, id, selected, draftVersion }: Artifact, revisionId: string) =>
  invoke<Artifact>("restore_document", { chatId, id, selected, draftVersion, revisionId });

export const exportVersion = ({ chatId, id }: Owner, revisionId: string) =>
  invoke<boolean>("export_document", { chatId, id, revisionId });
