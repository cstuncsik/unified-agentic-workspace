<script setup lang="ts">
import { onMounted, ref } from "vue";
import { useAppConfigStore } from "../stores/appConfig";
import { useToast } from "../composables/useToast";
import type { EditConfig } from "../types/appConfig";

const appConfig = useAppConfigStore();
const toast = useToast();

// Display names only — the id list itself comes from the backend response
// (services/config.rs::PTY_AGENT_IDS via edit_view), so a new PTY adapter
// shows up here without a frontend change. Unmapped ids fall back to the id.
const LABELS: Record<string, string> = {
  "claude-code": "Claude Code",
  codex: "Codex",
  gemini: "Gemini",
};
const label = (id: string) => LABELS[id] ?? id;

const agentIds = ref<string[]>([]);
const bins = ref<Record<string, string>>({});
const argsText = ref<Record<string, string>>({});
const fontSize = ref(13);
const submitting = ref(false);
const loaded = ref(false);
const loadError = ref<string | null>(null);

onMounted(async () => {
  try {
    const cfg = await appConfig.getForEdit();
    agentIds.value = Object.keys(cfg.agents); // BTreeMap-sorted on the backend
    for (const id of agentIds.value) {
      bins.value[id] = cfg.agents[id]?.bin ?? "";
      argsText.value[id] = (cfg.agents[id]?.args ?? []).join("\n");
    }
    fontSize.value = cfg.fontSize;
    if (cfg.warning) toast.error(cfg.warning);
    loaded.value = true;
  } catch (e) {
    // Keep the form hidden: showing empty fields here would let a Save wipe
    // the real config the load failed to fetch.
    loadError.value = String(e);
    toast.error(String(e));
  }
});

async function save() {
  if (!Number.isInteger(fontSize.value) || fontSize.value < 6 || fontSize.value > 72) {
    toast.error("Font size must be 6–72.");
    return;
  }
  const edits: EditConfig = { agents: {}, fontSize: fontSize.value };
  for (const id of agentIds.value) {
    const bin = bins.value[id]?.trim();
    edits.agents[id] = {
      bin: bin ? bin : null,
      args: (argsText.value[id] ?? "")
        .split("\n")
        .map((s) => s.trim())
        .filter(Boolean),
    };
  }
  submitting.value = true;
  const res = await appConfig.save(edits);
  submitting.value = false;
  if (res.ok) toast.success("Settings saved.");
  else toast.error(res.error);
}
</script>

<template>
  <section data-testid="settings-view">
    <!-- h1 (not the views' h2): Settings renders outside the workspace header,
         so this is the page's only heading. -->
    <h1 class="view-title">Settings</h1>
    <p v-if="loadError" class="error">{{ loadError }}</p>
    <p v-else-if="!loaded" class="muted">Loading settings…</p>
    <form v-else class="settings" @submit.prevent="save">
      <fieldset v-for="id in agentIds" :key="id" class="settings__agent">
        <legend>{{ label(id) }}</legend>
        <label class="settings__field">
          <span>Binary</span>
          <input
            v-model="bins[id]"
            class="re-input"
            type="text"
            spellcheck="false"
            autocorrect="off"
            autocapitalize="off"
            :placeholder="id"
            :aria-label="`${label(id)} binary`"
            :data-testid="`bin-${id}`"
          />
        </label>
        <label class="settings__field">
          <span>Args (one per line)</span>
          <textarea
            v-model="argsText[id]"
            class="re-textarea"
            rows="3"
            spellcheck="false"
            autocorrect="off"
            autocapitalize="off"
            :aria-label="`${label(id)} args`"
            :data-testid="`args-${id}`"
          ></textarea>
        </label>
      </fieldset>

      <label class="settings__field">
        <span>Terminal font size</span>
        <input
          v-model.number="fontSize"
          class="re-input"
          type="number"
          min="6"
          max="72"
          aria-label="Terminal font size"
          data-testid="font-size"
        />
      </label>

      <button
        class="re-button"
        data-variant="brand"
        type="submit"
        :disabled="submitting"
        data-testid="settings-save"
      >
        Save
      </button>
      <p class="muted settings__note">Terminal colours: edit <code>theme</code> in config.json.</p>
    </form>
  </section>
</template>

<style scoped>
.view-title {
  margin: 0 0 0.25rem;
  font-size: 1.2rem;
}
.muted {
  color: var(--re-color-text-muted);
}
.error {
  color: var(--re-color-danger-text);
}
.settings {
  display: flex;
  flex-direction: column;
  gap: 1rem;
  max-width: 40rem;
}
.settings__agent {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  border: 1px solid var(--re-color-border);
  border-radius: var(--re-radius-md, 6px);
  padding: 0.75rem;
}
.settings__field {
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}
.settings__note {
  font-size: 0.8rem;
}
</style>
