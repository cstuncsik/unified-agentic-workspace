import type { Format } from "../types/artifact";
import { errors, type Display, type Failure } from "./protocol";
import { sandbox } from "./sandbox";

type Request = { revision: string; step: number } & (
  | { format: Format; source: string }
  | { target: number }
);

let active: Awaited<ReturnType<typeof sandbox>> | undefined;
let current = "";
let next = 0;
self.onmessage = async ({ data }: MessageEvent<Request>) => {
  const { revision, step } = data;
  if (next !== step || (step && current !== revision)) return;
  next++;
  const reply = (data: Display) => self.postMessage(data);
  try {
    if ("source" in data && step === 0) {
      current = revision;
      active = await sandbox(data.format, data.source);
      reply({ revision, step, tree: active.render() });
    } else if ("target" in data && active) {
      reply({ revision, step, tree: active.click(data.target) });
    }
  } catch (e) {
    const error =
      typeof e === "string" && Object.prototype.hasOwnProperty.call(errors, e)
        ? (e as Failure)
        : "unavailable";
    reply({ revision, step, error });
  }
};
