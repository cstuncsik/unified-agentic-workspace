<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, watch } from "vue";
import { ArrowLeft, ArrowRight, Check, Plus, ShieldAlert, Trash2 } from "@lucide/vue";
import { inspectAutomation, saveAutomation } from "../../api/automations";
import { useConfirm } from "../../composables/useConfirm";
import { useChatStore } from "../../stores/chat";
import type { Plan, Schedule } from "../../types/automation";
import type { Review } from "../../types/chat";
import { modes, newPlan, when } from "../../utils/automation";
import { budget } from "../../utils/context";
import { literal, toolJson } from "../../utils/tools";
import ContextList from "../ContextList.vue";
import ScheduleFields from "./ScheduleFields.vue";
import AutomationAccess from "./AutomationAccess.vue";

const props = defineProps<{ schedule?: Schedule }>();
const emit = defineEmits<{ cancel: []; saved: [id: string] }>();
const { confirm } = useConfirm();
const chat = useChatStore();
const initial = props.schedule?.plan ?? newPlan();
if (!props.schedule && chat.selected) {
  const { model, account } = chat.selected;
  Object.assign(initial, { model, accountId: account.id, revision: account.revision });
}
// The dialog edits a detached copy. A history refresh or failed save must
// never change the plan that was inspected and shown for consent.
const original = JSON.stringify(initial);
const plan = ref<Plan>(JSON.parse(original));
const steps = ["Schedule", "Access", "Review"];
const page = ref(0);
const body = ref<HTMLElement>();
const access = ref<InstanceType<typeof AutomationAccess>>();
const review = shallowRef<Review>();
const consent = ref(false);
const busy = ref(false);
const error = ref("");
const sourceIds = computed(() => review.value?.history.map((item) => item.id) ?? []);
const missing = computed(() => plan.value.sources.filter((id) => !sourceIds.value.includes(id)));
const excluded = computed({
  get: () => sourceIds.value.filter((id) => !plan.value.sources.includes(id)),
  set(ids: string[]) {
    plan.value.sources = [...missing.value, ...sourceIds.value.filter((id) => !ids.includes(id))];
  },
});
const unrestricted = computed(() => plan.value.mode === "unrestricted");
const definitions = computed(
  () =>
    review.value?.tools?.definitions.filter(
      (tool) => !["run_command", "run_tests", "git_commit"].includes(tool.name),
    ) ?? [],
);
const blocked = computed(() => {
  const { name, prompt, timing, notification } = plan.value;
  if (page.value === 0) {
    return (
      !name.trim() ||
      !prompt.trim() ||
      (!timing.date && !timing.weekdays.length) ||
      (notification.quietStart !== null && notification.quietStart === notification.quietEnd)
    );
  }
  if (page.value === 1) return access.value?.blocked ?? true;
  return (
    !review.value ||
    !!missing.value.length ||
    budget(review.value, excluded.value).blocked ||
    (unrestricted.value && !consent.value) ||
    plan.value.rules.some((rule) => !definitions.value.some((item) => item.name === rule.tool))
  );
});

watch(
  plan,
  () => {
    consent.value = false;
    error.value = "";
  },
  { deep: true, flush: "sync" },
);
watch(page, async () => {
  consent.value = false;
  error.value = "";
  await nextTick();
  if (!body.value) return;
  body.value.scrollTop = 0;
  body.value.focus();
});
async function cancel() {
  if (busy.value) return false;
  return (
    JSON.stringify(plan.value) === original ||
    confirm("Your automation changes haven’t been saved.", "Discard changes?", "Discard")
  );
}
defineExpose({ cancel });

async function advance() {
  if (blocked.value || busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    if (page.value === 0) {
      page.value = 1;
    } else if (page.value === 1) {
      // Build the catalog before editing rules. Stale or invalid rules must
      // remain removable even when they no longer match a tool definition.
      const snapshot = await inspectAutomation({ ...plan.value, rules: [] });
      review.value = snapshot;
      for (const part of snapshot.history) {
        if (
          (part.kind === "artifact" || part.kind === "delegatedArtifact") &&
          !plan.value.sources.includes(part.id)
        )
          plan.value.sources.push(part.id);
      }
      page.value = 2;
    } else if (review.value) {
      const id = await saveAutomation(
        props.schedule,
        plan.value,
        review.value,
        unrestricted.value && consent.value,
      );
      emit("saved", id);
    }
  } catch (e) {
    consent.value = false;
    error.value =
      typeof e === "string"
        ? e
        : "Couldn’t confirm this automation. Review its settings and try again.";
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <ol aria-label="Automation setup" class="steps">
    <li v-for="(step, i) of steps" :key="step" :aria-current="page === i ? 'step' : undefined">
      <span
        ><Check v-if="page > i" :size="13" /><template v-else>{{ i + 1 }}</template></span
      >{{ step }}
    </li>
  </ol>
  <form
    id="automation-editor"
    ref="body"
    tabindex="-1"
    class="re-dialog__body editor"
    :aria-label="steps[page]"
    @submit.prevent="advance"
  >
    <fieldset :disabled="busy">
      <ScheduleFields v-if="page === 0" v-model="plan" />
      <AutomationAccess v-else-if="page === 1" ref="access" v-model="plan" />
      <template v-else-if="review">
        <div class="summary">
          <h3>{{ plan.name }}</h3>
          <p>
            {{ when(plan.timing) }} ·
            {{ plan.timing.skipMissed ? "Skip missed runs" : "Catch up once" }}
          </p>
          <p>
            {{
              plan.append
                ? "Append to " + chat.byId.get(plan.chatId!)?.preview
                : "New chat for each run"
            }}
          </p>
          <p v-if="plan.notification.enabled">
            Desktop alerts{{
              plan.notification.quietStart
                ? " · Quiet " + plan.notification.quietStart + "–" + plan.notification.quietEnd
                : ""
            }}
          </p>
          <h3>
            {{ plan.agent ? "Local agent" : review.model }} ·
            <bdi>{{ literal(review.accountName) }}</bdi>
          </h3>
          <p>
            <bdi>{{ literal(review.endpoint) }}</bdi>
          </p>
          <p class="mode" :class="{ danger: unrestricted }">{{ modes[plan.mode] }}</p>
        </div>
        <ContextList v-model:excluded="excluded" :review="review" editable automation />
        <div v-if="missing.length">
          <p role="alert">
            {{ missing.length }}
            {{ missing.length === 1 ? "selected source is" : "selected sources are" }} unavailable.
            Return to Access or remove the missing selections.
          </p>
          <button
            class="re-button"
            type="button"
            data-variant="secondary"
            @click="plan.sources = plan.sources.filter((id) => sourceIds.includes(id))"
          >
            Remove missing selections
          </button>
        </div>
        <template v-if="plan.mode === 'preapproved'">
          <h3>Exact rules</h3>
          <p>
            Match one tool and its arguments at the reviewed destination. Other requests pause for
            approval. Leave credentials out of these rules.
          </p>
          <p v-if="plan.tools.coding && plan.tools.coding.mode !== 'inspect'">
            Commands, tests and commits always need individual review in this mode so you can check
            the executable or file contents first.
          </p>
          <p v-if="plan.tools.mcp">MCP calls must also match the server’s saved permissions.</p>
          <div v-for="(rule, index) in plan.rules" :key="index" class="rule">
            <label
              >Tool
              <select
                class="re-input"
                v-model="rule.tool"
                required
                @change="rule.argumentsText = '{}'"
              >
                <option
                  v-if="!definitions.some((d) => d.name === rule.tool)"
                  :value="rule.tool"
                  disabled
                >
                  Unavailable tool
                </option>
                <option v-for="tool in definitions" :key="tool.name" :value="tool.name">
                  {{ tool.name }}
                </option>
              </select>
            </label>
            <button
              class="re-button icon delete"
              data-variant="ghost"
              type="button"
              :aria-label="'Remove rule ' + (index + 1)"
              @click="plan.rules.splice(index, 1)"
            >
              <Trash2 :size="16" />
            </button>
            <details v-if="definitions.some((d) => d.name === rule.tool)">
              <summary>Argument schema</summary>
              <pre tabindex="0">{{
                toolJson(definitions.find((t) => t.name === rule.tool)?.schema)
              }}</pre>
            </details>
            <label
              >Exact arguments (JSON object)
              <textarea
                class="re-textarea"
                rows="3"
                v-model="rule.argumentsText"
                required
                spellcheck="false"
              />
            </label>
          </div>
          <button
            type="button"
            class="re-button add"
            data-variant="secondary"
            :disabled="!definitions.length"
            @click="plan.rules.push({ tool: definitions[0].name, argumentsText: '{}' })"
          >
            <Plus :size="16" />Add rule
          </button>
        </template>
        <div class="consent" v-if="unrestricted">
          <h3><ShieldAlert :size="18" />Unrestricted access</h3>
          <p>
            Enabled tools can act without asking, change files with your OS permissions, affect
            other services and incur charges. You can stop a run or disable this automation at any
            time.
          </p>
          <label class="check">
            <input type="checkbox" data-testid="automation-consent" required v-model="consent" />
            I authorize unrestricted execution for this automation.
          </label>
        </div>
      </template>
    </fieldset>
  </form>
  <div class="re-dialog__footer">
    <p v-if="error" role="alert">{{ error }}</p>
    <p
      v-if="
        page === 0 &&
        plan.notification.quietStart !== null &&
        plan.notification.quietStart === plan.notification.quietEnd
      "
      role="alert"
    >
      Choose different start and end times for quiet hours.
    </p>
    <button
      type="button"
      class="re-button"
      data-variant="ghost"
      :disabled="busy"
      @click="page > 0 ? page-- : emit('cancel')"
    >
      <ArrowLeft v-if="page > 0" :size="15" />{{ page > 0 ? "Back" : "Cancel" }}
    </button>
    <button
      type="submit"
      form="automation-editor"
      class="re-button"
      :data-variant="page === 2 && unrestricted ? 'danger' : 'brand'"
      data-testid="automation-next"
      :disabled="busy || blocked"
    >
      {{ page === 0 ? "Continue" : page === 1 ? "Review" : "Save and enable" }}
      <ArrowRight v-if="page < 2" :size="15" />
    </button>
  </div>
</template>
<style scoped>
.steps,
.steps li,
.steps span,
.editor :deep(h3) {
  display: flex;
  align-items: center;
  gap: 8px;
}
.steps {
  justify-content: space-around;
  list-style: none;
  margin: 0;
  padding: 12px;
  border-bottom: var(--re-border-default);
  font-size: 13px;
  font-weight: 550;
  color: var(--re-color-text-muted);
}
.steps [aria-current] {
  color: var(--accent);
}
.steps span {
  width: 22px;
  height: 22px;
  justify-content: center;
  background: var(--re-color-bg-muted);
  border-radius: 50%;
  font-size: 12px;
}
.steps [aria-current] span {
  background: var(--active);
}
.editor {
  flex: 1;
  outline: none;
}
fieldset {
  min-width: 0;
  margin: 0;
  padding: 0;
  border: none;
}
.editor :deep(h3) {
  margin: 20px 0 8px;
  padding-top: 16px;
  border-top: var(--re-border-default);
  font-weight: 620;
}
.editor :deep(h3 svg) {
  color: var(--accent);
}
.editor :deep(.line),
.editor :deep(.check) {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-top: 14px;
}
.editor :deep(.line) {
  justify-content: space-between;
}
.editor :deep(.line select) {
  margin: 0;
  width: auto;
  max-width: 100%;
}
.editor :deep(.check) {
  flex-wrap: nowrap;
  cursor: pointer;
}
.editor :deep(input:is([type="checkbox"], [type="radio"])) {
  margin-inline: 0;
  accent-color: var(--re-color-accent-600);
  flex: none;
  width: 17px;
  height: 17px;
  cursor: pointer;
}
.editor :deep(.item) {
  display: flex;
  margin-top: 0;
}
.summary h3,
.consent h3 {
  display: block;
  border: 0;
  padding: 0;
  margin: 9px 0 3px;
}
.summary h3:first-child {
  margin-top: 0;
  font-size: 17px;
}
.summary {
  margin-bottom: 18px;
}
.summary .mode {
  font-weight: 630;
  color: var(--accent);
  margin-top: 5px;
}
.consent {
  margin-top: 14px;
  padding: 15px;
  border-radius: 11px;
  background: color-mix(in srgb, var(--re-color-danger-text) 8%, transparent);
}
.consent h3,
.summary .danger,
.consent h3 svg {
  color: var(--re-color-danger-text);
}
.consent h3 {
  display: flex;
  margin-top: 0;
}
.consent p {
  color: var(--re-color-text);
}
.rule {
  margin-top: 10px;
  padding: 14px;
  border-radius: 12px;
  background: var(--re-color-bg-subtle);
  display: grid;
  gap: 10px;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: end;
}
.rule details,
.rule label:last-child {
  grid-column: 1/-1;
}
.rule summary {
  cursor: pointer;
  color: var(--accent);
  font-size: 13px;
}
.rule pre,
.rule textarea {
  font: 13px/1.5 monospace;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.rule pre {
  max-height: 25vh;
  overflow: auto;
}
.add {
  margin-top: 12px;
}
.re-dialog__footer p {
  flex-basis: 100%;
  max-height: 20vh;
  overflow: auto;
  margin: 0;
}
@media (max-width: 420px) {
  .steps {
    padding-inline: 5px;
    gap: 5px;
    font-size: 12px;
  }
  .steps li {
    gap: 4px;
  }
}
</style>
