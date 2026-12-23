<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Check, ChevronRight } from "@lucide/vue";
import type { DiscoveredTool, Integration } from "../../types/tools";
import { toolJson } from "../../utils/tools";
import { setPermission } from "../../api/tools";

const props = defineProps<{
  tool: DiscoveredTool;
  integration: Integration;
  projectId: string | null;
  busy: boolean;
}>();
const emit = defineEmits<{ saving: [value: boolean]; saved: []; dirty: [value: boolean] }>();
const permission = ref(props.tool.permission);
const initial = toolJson(props.tool.arguments ?? {});
const args = ref(initial);
const changed = computed(
  () =>
    permission.value !== props.tool.permission ||
    (permission.value === "preapproved" && args.value !== initial),
);
watch(changed, (value) => emit("dirty", value));
const error = ref("");
const saving = ref(false);

function exactArguments() {
  try {
    const value: unknown = JSON.parse(args.value);
    if (value && typeof value === "object" && !Array.isArray(value)) return value;
  } catch {
    // A parse error could include private argument text. Keep the error local and generic.
  }
  throw "Enter one JSON object with the exact arguments to allow.";
}

async function save() {
  if (!changed.value || saving.value || props.busy) return;
  const { id, revision } = props.integration;
  const { name, fingerprint } = props.tool;
  error.value = "";
  saving.value = true;
  emit("saving", true);
  try {
    await setPermission({
      id,
      revision,
      projectId: props.projectId,
      name,
      fingerprint,
      permission: permission.value,
      arguments: permission.value === "preapproved" ? exactArguments() : null,
      // Preserve duplicate keys and numeric spelling for strict engine validation.
      argumentsText: permission.value === "preapproved" ? args.value : null,
    });
    emit("saved");
  } catch (e) {
    error.value =
      typeof e === "string"
        ? e
        : "Couldn’t change this permission. Refresh the tools and try again.";
  } finally {
    saving.value = false;
    if (error.value) emit("saving", false);
  }
}
</script>
<template>
  <form data-testid="permission-row" :data-name="tool.name" @submit.prevent="save">
    <div class="row">
      <details>
        <summary title="View the tool definition">
          <ChevronRight :size="14" /><bdi>{{ tool.name }}</bdi>
        </summary>
        <p>{{ tool.description }}</p>
        <pre tabindex="0">{{ toolJson(tool.schema) }}</pre>
      </details>
      <select
        v-model="permission"
        class="re-select"
        :aria-label="'Permission for ' + tool.name"
        data-testid="permission-mode"
        :disabled="busy"
        @change="error = ''"
      >
        <option value="off">Off</option>
        <option value="ask">Ask every time</option>
        <option v-if="tool.readOnly" value="readOnly">Read-only</option>
        <option value="preapproved">Preapproved</option>
      </select>
    </div>
    <template v-if="permission === 'preapproved'">
      <label
        >Exact arguments
        <textarea
          v-model="args"
          data-testid="permission-args"
          class="re-textarea"
          :disabled="busy"
          spellcheck="false"
          rows="3"
          @input="error = ''"
        />
      </label>
      <p>
        Matching calls run automatically. Other inputs need approval. Leave credentials out of these
        saved rules.
      </p>
    </template>
    <p v-if="permission === 'readOnly'">
      Allow inspections without asking. Only enable this if you trust the server’s claim that this
      tool cannot make changes.
    </p>
    <p v-if="error" role="alert">{{ error }}</p>
    <div v-if="changed" class="actions">
      <button
        class="re-button"
        data-size="sm"
        type="button"
        data-variant="ghost"
        :disabled="busy"
        @click="
          permission = tool.permission;
          args = initial;
          error = '';
        "
      >
        Reset
      </button>
      <button
        type="submit"
        class="re-button"
        data-size="sm"
        data-variant="brand"
        :disabled="busy"
        data-testid="save-permission"
      >
        <Check :size="14" />{{ saving ? "Saving…" : "Save permission" }}
      </button>
    </div>
  </form>
</template>
<style scoped>
form {
  border-top: 1px solid var(--re-color-border);
  padding: 9px 0;
}
.row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  gap: 8px;
  align-items: start;
}
summary {
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 6px;
  min-height: 32px;
  font-weight: 550;
  border-radius: 6px;
}
summary::-webkit-details-marker {
  display: none;
}
details[open] svg {
  transform: rotate(90deg);
}
details[open] {
  grid-column: 1/-1;
}
details[open] + select {
  justify-self: end;
}
summary svg {
  color: var(--re-color-text-muted);
}
.re-select {
  font-size: 13px;
  height: 32px;
  background-color: var(--re-color-surface);
}
pre,
.re-textarea {
  width: 100%;
  min-width: 0;
  max-height: 22vh;
  margin: 6px 0 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font:
    12px/1.55 ui-monospace,
    monospace;
  padding: 8px;
  background: var(--re-color-bg-muted);
  border-radius: 7px;
  overflow: auto;
}
p,
label {
  font-size: 12px;
  color: var(--re-color-text-muted);
  margin-top: 5px;
}
label {
  display: block;
  font-weight: 550;
}
.actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 8px;
}
[role="alert"] {
  color: var(--re-color-danger-text);
}
@container (width < 390px) {
  .row {
    grid-template-columns: minmax(0, 1fr);
    gap: 4px;
  }
}
</style>
