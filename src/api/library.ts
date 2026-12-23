// v1 knowledge belongs to a chat or project. Legacy workspace projects do
// not share these commands, IDs, or storage.
import { invoke } from "@tauri-apps/api/core";
import type { Library, Scope, Source } from "../types/library";

export const library = (chatId: string | null, projectId: string | null = null) =>
  invoke<Library>("library", { chatId, projectId });

export const saveProject = (id: string | null, name: string, instructions: string) =>
  invoke<string>("save_project", { id, name, instructions });
export const removeProject = (id: string) => invoke<void>("remove_project", { id });
export const createChat = (projectId: string | null, temporary: boolean, adoptDraft: boolean) =>
  invoke<string>("create_chat", { projectId, temporary, adoptDraft });
export const moveChat = (id: string, projectId: string | null) =>
  invoke<void>("move_chat", { id, projectId });

export const savePrompt = (id: string | null, name: string, body: string) =>
  invoke<string>("save_prompt", { id, name, body });
export const removePrompt = (id: string) => invoke<void>("remove_prompt", { id });

export const setMemory = (scope: Scope, enabled: boolean) =>
  invoke<void>("set_memory", { ...scope, enabled });
export const saveMemory = (scope: Scope, id: string | null, body: string, runId: string | null) =>
  invoke<string>("save_memory", { ...scope, id, body, runId });
export const removeMemory = (scope: Scope, id: string) =>
  invoke<void>("remove_memory", { ...scope, id });

export const importFile = (
  input: Scope & { replace: string | null; name: string; data: string; size: number },
) => invoke<Source>("import_file", { input });
export const removeFile = (id: string) => invoke<void>("remove_file", { id });
