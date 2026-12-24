import { markup, type StaticFormat } from "./markup";
import { failure, type Display } from "./protocol";

type Request = { format: StaticFormat; source: string; revision: string; step: number };
self.onmessage = ({ data }: MessageEvent<Request>) => {
  const { format, source, revision, step } = data;
  if (step !== 0) return;
  try {
    self.postMessage({ revision, step, tree: markup(format, source) } satisfies Display);
  } catch (error) {
    self.postMessage({ revision, step, error: failure(error) } satisfies Display);
  }
};
