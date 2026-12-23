import { invoke } from "@tauri-apps/api/core";
import type { DiscoveredTool, Integration } from "../types/tools";

type Identity = Pick<Integration, "id" | "revision">;
type IntegrationInput = Partial<Identity> &
  Pick<Integration, "name" | "kind" | "server"> & {
    trusted: boolean;
    key?: string;
    clearKey?: boolean;
  };
type PermissionInput = Identity &
  Pick<DiscoveredTool, "name" | "fingerprint" | "permission" | "arguments"> & {
    projectId: string | null;
    argumentsText: string | null;
  };

export const listIntegrations = (projectId: string | null) =>
  invoke<Integration[]>("list_integrations", { projectId });
export const saveIntegration = (input: IntegrationInput) =>
  invoke<Integration>("save_integration", { input });
export const testIntegration = ({ id, revision }: Identity) =>
  invoke<Integration>("test_integration", { id, revision });
export const stopIntegrationTest = (id: string) => invoke<void>("stop_integration_test", { id });
export const removeIntegration = ({ id, revision }: Identity) =>
  invoke<void>("remove_integration", { id, revision });
export const setPermission = (input: PermissionInput) => invoke<void>("set_permission", { input });
export const decideTool = (id: string, approve: boolean) =>
  invoke<void>("decide_tool", { id, approve });
export const openSource = (url: string) => invoke<void>("open_source", { url });
