export interface ProjectSummary {
  id: string;
  name: string;
}

export interface Project extends ProjectSummary {
  instructions: string;
  memoryEnabled: boolean;
}

export interface SavedPrompt {
  id: string;
  name: string;
  body: string;
}

export interface Memory {
  id: string;
  projectId: string | null;
  body: string;
  provenance: string;
}

export interface Scope {
  chatId: string | null;
  projectId: string | null;
}

export interface Source extends Scope {
  id: string;
  name: string;
  size: number;
  mime: string;
  excluded: boolean;
  excludedPassages: number;
  version: number;
  hash: string;
  status: "ready" | "failed" | "processing";
  error: string | null;
  mode: "direct" | "search";
}

export interface Library {
  projects: ProjectSummary[];
  project: Project | null;
  prompts: SavedPrompt[];
  memories: Memory[];
  personalEnabled: boolean;
  files: Source[];
}
