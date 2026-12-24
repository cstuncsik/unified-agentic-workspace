import { invoke } from "@tauri-apps/api/core";
import type { Automations, AutomationAction, Plan, Schedule } from "../types/automation";
import type { Review } from "../types/chat";

export const listAutomations = () => invoke<Automations>("list_automations");
export const inspectAutomation = (plan: Plan) => invoke<Review>("inspect_automation", { plan });
export const saveAutomation = (
  schedule: Schedule | undefined,
  plan: Plan,
  review: Review,
  consent: boolean,
) =>
  invoke<string>("save_automation", {
    id: schedule?.id ?? null,
    version: schedule?.version ?? null,
    plan,
    review,
    consent,
  });
export const automationAction = (id: string, action: AutomationAction) =>
  invoke<void>("automation_action", { id, action });
