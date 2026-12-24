<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from "vue";
import { CircleAlert, RotateCcw, ShieldCheck, Square } from "@lucide/vue";
import type { Format } from "../types/artifact";
import MarkupRenderer from "../preview/markup.worker?worker&inline";
import { displayTree } from "../preview/display";
import { errors, type Display, type Failure } from "../preview/protocol";
import sheet from "../preview/display.css?inline";

const props = defineProps<{ format: Format; source: string; revisionId: string }>();
defineEmits<{ edit: [] }>();
const surface = ref<HTMLElement>();
const state = ref<"loading" | "ready" | "stopped" | "failed">("loading");
const failure = ref<Failure>("unavailable");
let worker: Worker | undefined;
let timeout: number | undefined;
let root: ShadowRoot;
let generation = 0;

function stop(error?: Failure) {
  generation++;
  window.clearTimeout(timeout);
  worker?.terminate();
  worker = undefined;
  root.replaceChildren();
  failure.value = error ?? "unavailable";
  state.value = error ? "failed" : "stopped";
}

async function run() {
  stop();
  const token = generation;
  state.value = "loading";
  const { format, source, revisionId: revision } = props;
  let step = 0;
  let pending = true;
  let focused: number | undefined;
  const style = document.createElement("style");
  style.textContent = sheet;
  function arm() {
    pending = true;
    timeout = window.setTimeout(() => stop("timeout"), 5000);
  }
  try {
    arm();
    const Renderer =
      format === "markdown" || format === "svg" || format === "code"
        ? MarkupRenderer
        : (await import("../preview/renderer.worker?worker&inline")).default;
    if (token !== generation) return;
    const instance = (worker = new Renderer());
    instance.onerror = (event) => {
      event.preventDefault();
      if (worker === instance) stop("unavailable");
    };
    instance.onmessageerror = () => {
      if (worker === instance) stop("display");
    };
    instance.onmessage = ({ data }: MessageEvent<Display>) => {
      if (worker !== instance || !pending || data?.revision !== revision || data.step !== step)
        return;
      window.clearTimeout(timeout);
      pending = false;
      if ("error" in data)
        return stop(
          Object.prototype.hasOwnProperty.call(errors, data.error) ? data.error : "runtime",
        );
      try {
        const tree = displayTree(data.tree);
        const wasFocused = document.activeElement === surface.value;
        root.replaceChildren(style, tree.root);
        state.value = "ready";
        if (wasFocused && focused !== undefined) {
          const buttons = Array.from(root.querySelectorAll("button"));
          buttons.find((b) => tree.targets.get(b) === focused)?.focus({ preventScroll: true });
        }
        if (format !== "react" && format !== "html") {
          instance.terminate();
          worker = undefined;
          return;
        }
        tree.root.onclick = (e) => {
          if (pending || instance !== worker || !(e.target instanceof Element)) return;
          const target = tree.targets.get(e.target);
          if (target === undefined) return;
          focused = root.activeElement ? tree.targets.get(root.activeElement) : undefined;
          arm();
          instance.postMessage({ revision, step: ++step, target });
        };
      } catch {
        stop("display");
      }
    };
    instance.postMessage({ revision, step, format, source });
  } catch {
    if (token === generation) stop("unavailable");
  }
}
onMounted(() => {
  // Shadow DOM contains styling only. It is never used for sandboxing.
  root = surface.value!.attachShadow({ mode: "open" });
  run();
});
watch(() => [props.format, props.source, props.revisionId], run);
onUnmounted(() => stop());
</script>

<template>
  <section class="stage" aria-label="Artifact preview" :data-state="state">
    <div class="status">
      <ShieldCheck :size="15" />
      <span role="status">{{
        state === "loading"
          ? "Rendering locally…"
          : state === "stopped"
            ? "Preview stopped"
            : state === "failed"
              ? "Preview unavailable"
              : "Isolated · Network off"
      }}</span>
      <button
        v-if="state === 'loading' || state === 'ready'"
        class="re-button"
        data-variant="ghost"
        data-size="sm"
        aria-label="Stop preview"
        @click="stop()"
      >
        <Square :size="12" /> Stop
      </button>
      <button
        v-else
        class="re-button"
        data-variant="ghost"
        data-size="sm"
        aria-label="Restart preview"
        @click="run"
      >
        <RotateCcw :size="13" /> Restart
      </button>
    </div>
    <div ref="surface" v-show="state === 'ready'" class="surface" data-testid="preview-surface" />
    <template v-if="state === 'failed' || state === 'stopped'">
      <div class="notice" role="alert">
        <CircleAlert v-if="state === 'failed'" :size="18" />
        <div>{{ state === "failed" ? errors[failure] : "Your source is intact." }}</div>
        <button class="re-button" data-variant="ghost" data-size="sm" @click="$emit('edit')">
          Edit source
        </button>
      </div>
      <pre>{{ source }}</pre>
    </template>
  </section>
</template>

<style scoped>
.stage {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  min-width: 0;
  overflow: hidden;
  background: var(--re-color-bg);
  border: 1px solid var(--re-color-border);
  border-radius: 12px;
}
.status,
.notice {
  display: flex;
  align-items: center;
  padding: 6px 10px 6px 14px;
  gap: 7px;
  color: var(--re-color-text-muted);
  font-size: 12px;
  border-bottom: 1px solid var(--re-color-border);
}
.status svg {
  color: var(--accent);
}
.status button,
.notice button {
  margin-left: auto;
  gap: 6px;
  flex: none;
}
.surface {
  flex: 1;
  min-height: 0;
  overflow: auto;
  contain: strict;
  isolation: isolate;
  padding: 16px;
}
.notice {
  background: var(--active);
  color: var(--re-color-text);
  padding-block: 12px;
  overflow: auto;
  max-height: 50%;
}
pre {
  flex: 1;
  overflow: auto;
  margin: 0;
  padding: 14px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font: 12px/1.6 monospace;
}
</style>
