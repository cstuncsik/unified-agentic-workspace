import type { Destination } from "./chat";

export const formats = {
  markdown: "Markdown",
  code: "Code",
  html: "HTML",
  react: "React",
  svg: "SVG",
  mermaid: "Mermaid",
};

export type Format = keyof typeof formats;

export interface ArtifactRef {
  artifactId: string;
  revisionId: string;
}

export interface ArtifactSummary {
  chatId: string;
  id: string;
  title: string;
  format: Format;
  selected: string;
  dirty: boolean;
  links: { runId: string; revisionId: string; number: number }[];
}

export interface Revision {
  id: string;
  number: number;
  base: string | null;
  format: Format;
  source: string;
  kind: "user" | "model" | "restore";
  createdAt: string;
  runId: string | null;
  originLocal: boolean;
  destination: Destination | null;
  conflict: boolean;
}

export interface Artifact extends ArtifactSummary {
  draft: string | null;
  draftBase: string | null;
  draftVersion: number;
  revisions: Revision[];
}
