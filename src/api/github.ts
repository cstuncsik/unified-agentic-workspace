import { invoke } from "@tauri-apps/api/core";

export type Part = "pull" | "checks" | "reviews";
type Detail = { updated: string; label: string };
export interface Pull {
  repository: string;
  number: number;
  title: string;
  state: "draft" | "open" | "closed" | "merged";
  head: string;
  updated: string;
  reviews: Detail | null;
  checks: Detail | null;
}
export type Status = { login: string | null; pulls: Record<string, Pull> };
export const status = () => invoke<Status>("github_status");
export const connect = (token: string) => invoke<string>("connect_github", { token });
export const disconnect = () => invoke<void>("disconnect_github");
export const refresh = (chatId: string, checkoutId: string, part: Part) =>
  invoke<Pull>("refresh_github", { chatId, checkoutId, part });
export const link = (chatId: string, checkoutId: string, url: string) =>
  invoke<Pull>("link_github", { chatId, checkoutId, url });
export const open = (chatId: string, { repository, number }: Pull) =>
  invoke<void>("open_github", { chatId, repository, number });
