import { defineStore } from "pinia";
import { computed, ref, shallowRef } from "vue";
import { library } from "../api/library";
import type { Library, ProjectSummary } from "../types/library";

// The sidebar needs the list of names, but only the open chat needs its
// instructions, files or memories. Never render the previous chat's scope
// during a switch or let a late refresh restore it.
export const useLibraryStore = defineStore("library", () => {
  const projects = shallowRef<ProjectSummary[]>([]);
  const byId = computed(() => new Map(projects.value.map((p) => [p.id, p])));
  const current = shallowRef<Library>();
  const error = ref("");
  const projectSheet = ref<string | null>();
  const reading = ref(false);
  let owner: string | null = null;
  let revision = 0;

  async function refresh() {
    const ticket = ++revision;
    error.value = "";
    try {
      const result = await library(owner);
      if (ticket !== revision) return;
      projects.value = result.projects;
      current.value = result;
    } catch {
      if (ticket !== revision) return;
      current.value = undefined;
      error.value = "Couldn’t load context. Check your storage and try again.";
    }
  }

  function select(chatId: string | null) {
    owner = chatId;
    current.value = undefined;
    return refresh();
  }

  return { projects, byId, current, error, reading, projectSheet, refresh, select };
});
