import { Channel, invoke } from "@tauri-apps/api/core";
import type { Account } from "../stores/providers";

export interface VoiceDestination {
  accountId: string;
  revision: number;
  model: string;
}
export interface DesktopPreferences {
  voice: VoiceDestination | null;
  shortcut: string | null;
}
interface Status {
  preferences: DesktopPreferences;
  active: boolean;
  available: boolean;
}

export const speechAccount = (account: Account) =>
  account.provider === "openAi" || account.provider === "compatible";
export const desktopPreferences = () => invoke<Status>("desktop_preferences");
export const saveDesktopPreferences = (input: DesktopPreferences) =>
  invoke<Status>("save_desktop_preferences", { input });
export const quitDesktop = () => invoke<void>("quit_desktop");
export const setQuickChat = (quick: boolean) => invoke<void>("set_quick_chat", { quick });

export const prepareDictation = (target: VoiceDestination, endpoint: string) =>
  invoke<string>("prepare_dictation", { target, endpoint });
export function recordDictation(id: string, onStart: () => void) {
  const started = new Channel<void>();
  started.onmessage = onStart;
  return invoke<string>("record_dictation", { id, started });
}
export const endDictation = (id: string, transcribe: boolean) =>
  invoke<void>("end_dictation", { id, transcribe });
