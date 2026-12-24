<script setup lang="ts">
import { computed, ref } from "vue";
import {
  ArrowUpRight,
  BadgeCheck,
  Ban,
  Check,
  ChevronRight,
  CircleAlert,
  CornerDownRight,
  Globe,
  Network,
  ShieldQuestion,
  Square,
  Wrench,
} from "@lucide/vue";
import { decideTool, openSource } from "../../api/tools";
import { useChatStore } from "../../stores/chat";
import type { Action } from "../../types/tools";
import { delegated, findings, literal, toolJson } from "../../utils/tools";
import CodingReview from "./CodingReview.vue";
import ChatUsage from "../ChatUsage.vue";

const props = defineProps<{ call: Action; active: boolean }>();
defineEmits<{ open: [id: string, runId?: string] }>();
const chat = useChatStore();
const deciding = ref(false);
const error = ref("");
const labels = {
  approval: "Needs approval",
  waiting: "Waiting",
  running: "Running",
  completed: "Completed",
  failed: "Failed",
  denied: "Denied",
  expired: "Expired",
  uncertain: "Outcome uncertain",
  stopped: "Stopped",
};
const icons = { web_search: Globe, delegate: Network, handoff: CornerDownRight };
const icon = computed(() => {
  switch (props.call.name) {
    case "web_search":
    case "delegate":
    case "handoff":
      return icons[props.call.name];
    default:
      return Wrench;
  }
});
const child = computed(() => props.call.childChatId && chat.byId.get(props.call.childChatId));
const pending = computed(() => props.call.status === "approval" && props.active);
const show = computed(
  () => pending.value || props.call.status === "failed" || props.call.status === "uncertain",
);
const citations = computed(() =>
  props.call.citations.flatMap((item) => {
    try {
      const url = new URL(item.url);
      if ((url.protocol === "https:" || url.protocol === "http:") && !url.username && !url.password)
        return [{ ...item, host: url.host }];
    } catch {
      // Never send malformed result data to the desktop opener.
    }
    return [];
  }),
);
const task = computed(() => delegated(props.call));
const result = computed(() => findings(props.call));
const coding = computed(
  () =>
    props.call.canApprove &&
    ["patch_file", "git_commit", "read_file", "git_diff", "run_tests", "run_command"].includes(
      props.call.name,
    ),
);
const argumentsText = computed(() => toolJson(props.call.arguments));

async function decide(approve: boolean) {
  if (deciding.value || !pending.value || (approve && !props.call.canApprove)) return;
  deciding.value = true;
  error.value = "";
  try {
    // Submit only the immutable proposal ID. The engine checks the current
    // policy and exact arguments again at dispatch.
    await decideTool(props.call.id, approve);
  } catch (e) {
    error.value =
      typeof e === "string" ? e : "Couldn’t confirm this decision. Check the saved status.";
    deciding.value = false;
  }
}

async function open(url: string) {
  error.value = "";
  try {
    await openSource(url);
  } catch {
    error.value = "Couldn’t open the source. Check the address and your default browser.";
  }
}
</script>
<template>
  <div class="action" data-testid="tool-call" :data-name="call.name" :data-status="call.status">
    <details :open="show">
      <summary>
        <component :is="icon" :size="16" class="symbol" />
        <strong
          ><bdi>{{ literal(call.label) }}</bdi></strong
        >
        <span class="status">
          <ShieldQuestion v-if="call.status === 'approval'" :size="15" />
          <BadgeCheck v-if="call.status === 'completed'" :size="14" />
          <Ban v-if="call.status === 'denied'" :size="14" />
          <Square v-if="call.status === 'stopped'" :size="12" />
          <CircleAlert v-if="['failed', 'uncertain', 'expired'].includes(call.status)" :size="14" />
          {{ pending && !call.canApprove ? "Blocked" : labels[call.status] }}
        </span>
        <ChevronRight :size="15" class="chevron" />
      </summary>
      <div class="body">
        <dl>
          <div>
            <dt>Destination</dt>
            <dd>
              <bdi>{{ literal(call.destination) }}</bdi>
            </dd>
          </div>
          <div>
            <dt>Permission</dt>
            <dd>
              <bdi>{{ literal(call.scope) }}</bdi> · Policy {{ call.policy }}
            </dd>
          </div>
          <div v-if="call.name.startsWith('mcp_')">
            <dt>Tool ID</dt>
            <dd>{{ call.name }}</dd>
          </div>
        </dl>
        <div data-testid="tool-arguments">
          <template v-if="task">
            <dl v-if="task.checkout">
              <div>
                <dt>Checkout</dt>
                <dd>{{ literal(task.checkout) }}</dd>
              </div>
              <div v-if="task.agent">
                <dt>Identity</dt>
                <dd>{{ literal(task.agent.identity) }} · Local agent · One request</dd>
              </div>
              <div v-if="task.agent">
                <dt>Launch</dt>
                <dd>{{ toolJson([task.agent.program, ...task.agent.args]) }}</dd>
              </div>
            </dl>
            <h4>Message to child</h4>
            <p class="output" tabindex="0">{{ literal(task.message) }}</p>
            <dl>
              <div>
                <dt>Allowance</dt>
                <dd>
                  {{ task.request.requests }}
                  {{ task.request.requests === 1 ? "request" : "requests" }} ·
                  {{ task.request.seconds }}s · Within shared limits
                </dd>
              </div>
              <div>
                <dt>Tools</dt>
                <dd>
                  {{
                    task.destinations.length ? task.destinations.map(literal).join("\n") : "None"
                  }}
                </dd>
              </div>
            </dl>
          </template>
          <template v-if="call.name === 'handoff' && result">
            <h4>Findings to send · Untrusted content</h4>
            <p class="output" tabindex="0">{{ literal(result.findings) }}</p>
            <ChatUsage :usage="result.usage" />
          </template>
          <details class="payload" v-if="task || (result && call.name === 'handoff')">
            <summary>
              {{
                task ? "Exact request and tool definitions" : "Exact findings, citations and usage"
              }}
            </summary>
            <pre tabindex="0">{{ argumentsText }}</pre>
          </details>
          <CodingReview v-else-if="coding" :call="call" />
          <template v-else>
            <h4>Arguments</h4>
            <pre tabindex="0">{{ argumentsText }}</pre>
          </template>
        </div>
        <template v-if="call.result">
          <h4>{{ call.status === "completed" ? "Result · Untrusted content" : "Outcome" }}</h4>
          <template v-if="call.name === 'delegate' && result">
            <p class="output" tabindex="0" data-testid="tool-result">
              {{ literal(result.findings) }}
            </p>
            <ChatUsage :usage="result.usage" />
          </template>
          <p v-else class="output" tabindex="0" data-testid="tool-result">
            {{ literal(call.result) }}
          </p>
        </template>
        <template v-if="pending">
          <p v-if="!call.canApprove" role="status">
            Deny this request to continue without running it.
          </p>
          <p v-else-if="call.name === 'delegate'">
            Only the reviewed task and tools will be available to this child. It shares the parent’s
            limits.
          </p>
          <p v-else-if="call.name === 'handoff'">
            Approving sends the displayed findings to the parent’s model.
          </p>
          <p v-else-if="coding">
            Approve once in the displayed checkout. The model receives the result.
          </p>
          <p v-else>
            Approving sends these arguments to the destination and shares its result with the model.
          </p>
          <div
            class="buttons"
            role="group"
            :aria-label="'Decision for ' + call.label + ' · ' + call.destination"
          >
            <button
              class="re-button"
              data-variant="secondary"
              data-testid="deny-tool"
              :disabled="deciding"
              @click="decide(false)"
            >
              Deny
            </button>
            <button
              v-if="call.canApprove"
              class="re-button"
              data-variant="brand"
              data-testid="approve-tool"
              :disabled="deciding"
              @click="decide(true)"
            >
              <Check :size="15" />Approve once
            </button>
          </div>
        </template>
      </div>
    </details>
    <button
      v-if="child"
      type="button"
      class="re-button child"
      data-variant="ghost"
      data-testid="open-delegation"
      :disabled="chat.busy && !chat.active"
      @click="$emit('open', child.id, call.childRunId ?? undefined)"
    >
      <CornerDownRight :size="15" />
      <span>{{ child.preview }}</span>
      <small v-if="call.status === 'running' && child.activity">{{
        child.activity === "approval"
          ? "Needs approval"
          : child.activity === "waiting"
            ? "Waiting"
            : child.activity === "writer"
              ? "Queued"
              : "Running"
      }}</small>
      <ArrowUpRight :size="15" />
    </button>
    <div v-if="citations.length" class="sources" aria-label="Web search sources">
      <a
        v-for="(source, index) in citations"
        :key="index"
        :href="source.url"
        :title="source.url"
        data-testid="tool-citation"
        rel="noopener noreferrer nofollow"
        target="_blank"
        @click.prevent="open(source.url)"
      >
        <Globe :size="14" /><bdi>{{ source.title }}</bdi
        ><small>{{ source.host }}</small
        ><ArrowUpRight :size="14" />
      </a>
    </div>
    <p v-if="error" role="alert">{{ error }}</p>
  </div>
</template>
<style scoped>
.action {
  margin-block: 9px;
  border: 1px solid var(--re-color-border);
  border-radius: 13px;
  background: var(--re-color-bg-subtle);
  font-size: 13px;
  line-height: 1.5;
}
[data-status="approval"] {
  border-color: color-mix(in srgb, var(--accent) 58%, var(--re-color-border));
  background: color-mix(in srgb, var(--accent) 4%, var(--re-color-bg));
}
summary,
.status,
.buttons,
a,
.child {
  display: flex;
  align-items: center;
  gap: 8px;
}
summary {
  list-style: none;
  cursor: pointer;
  padding: 10px 12px;
  border-radius: 12px;
}
summary:hover {
  background: var(--re-color-bg-muted);
}
summary::-webkit-details-marker {
  display: none;
}
.symbol,
[data-status="running"] .status,
.child {
  color: var(--accent);
}
summary strong {
  font-weight: 580;
}
.status,
.chevron,
dt,
p {
  color: var(--re-color-text-muted);
  font-size: 12px;
}
.status {
  margin-left: auto;
  gap: 4px;
  flex: none;
}
details[open] > summary .chevron {
  transform: rotate(90deg);
}
[data-status="approval"] .status {
  color: light-dark(#945206, #ffbe74);
  font-weight: 550;
}
[data-status="completed"] .status svg {
  color: light-dark(#08715e, #79d9af);
}
[data-status="failed"] .status,
[data-status="uncertain"] .status,
[role="alert"] {
  color: var(--re-color-danger-text);
}
[role="alert"] {
  margin: 0 12px 10px;
}
.body {
  padding: 0 14px 13px;
}
dl div {
  display: flex;
  gap: 7px;
  margin-top: 3px;
}
dt {
  width: 76px;
  flex: none;
}
dd {
  min-width: 0;
  overflow-wrap: anywhere;
  font-size: 12px;
  white-space: pre-wrap;
}
.payload {
  margin-block: 8px;
}
.payload summary {
  display: list-item;
  list-style: revert;
  padding: 4px 0;
  color: var(--accent);
  font-size: 12px;
}
.payload summary::-webkit-details-marker {
  display: revert;
}
.child small {
  font-size: 11px;
  flex: none;
}
h4 {
  margin: 11px 0 4px;
  font-size: 12px;
  font-weight: 580;
}
pre,
.output {
  margin: 0 0 9px;
  padding: 10px 12px;
  border-radius: 9px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  overflow: auto;
  background: var(--re-color-bg-muted);
  max-height: 26vh;
  color: var(--re-color-text);
  unicode-bidi: plaintext;
}
pre {
  font:
    12px/1.55 ui-monospace,
    monospace;
}
.buttons {
  justify-content: flex-end;
  margin-top: 12px;
  flex-wrap: wrap;
}
.buttons button {
  font-size: 13px;
}
.child,
a {
  font-size: 13px;
  padding: 6px 9px;
  margin: 0 4px 5px;
  max-width: calc(100% - 8px);
  justify-content: flex-start;
  border-radius: 8px;
  min-height: 31px;
  height: auto;
  white-space: normal;
  text-align: left;
}
a {
  color: var(--re-color-text);
  text-decoration: none;
  font-weight: 500;
}
a small {
  color: var(--re-color-text-muted);
  margin-left: auto;
}
a svg {
  color: var(--accent);
}
a:hover {
  background: var(--re-color-bg-muted);
}
a bdi,
.child span {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
@container (width < 420px) {
  summary {
    gap: 5px;
    padding: 9px;
  }
  .body {
    padding-inline: 9px;
  }
  .status svg {
    display: none;
  }
  .buttons button {
    padding-inline: 9px;
  }
  a small {
    max-width: 45%;
    font-size: 11px;
  }
}
</style>
