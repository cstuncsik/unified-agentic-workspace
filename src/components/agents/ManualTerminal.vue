<script setup lang="ts">
import { onMounted, onBeforeUnmount, ref } from "vue";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { invoke } from "@tauri-apps/api/core";
import "@xterm/xterm/css/xterm.css";
import { useAgents } from "../../stores/agents";
import { useAppConfigStore } from "../../stores/appConfig";

const props = defineProps<{ chat: string }>();
const sessions = useAgents();
const settings = useAppConfigStore();
const host = ref<HTMLDivElement>();
let cleanup: (() => void) | undefined;
onMounted(() => {
  if (!host.value) return;
  const chat = props.chat;
  const terminal = new Terminal({
    ...settings.terminal,
    cursorBlink: true,
    // CLI escape sequences can carry arbitrary URLs.
    linkHandler: { activate() {} },
    allowProposedApi: false,
  });
  const fit = new FitAddon();
  terminal.loadAddon(fit);
  terminal.open(host.value);
  let restoring = true;
  let queued = 0;
  const detach = sessions.attach(chat, (bytes) => {
    if (!restoring) return terminal.write(bytes);
    queued++;
    terminal.write(bytes, () => queued--);
  });
  restoring = false;
  const observer = new ResizeObserver(() => {
    if (!host.value?.clientWidth || !host.value.clientHeight) return;
    fit.fit();
    void invoke("resize_terminal", { chat, cols: terminal.cols, rows: terminal.rows }).catch(
      () => {},
    );
  });
  observer.observe(host.value);
  // Forward human input. Never echo automatic terminal replies from a replay.
  terminal.onData((text) => {
    if (queued) return;
    void invoke("terminal_input", { chat, text }).catch(() => {
      sessions.errors[chat] = "Input unavailable. Check the session or paste less text.";
    });
  });
  terminal.focus();
  cleanup = () => {
    observer.disconnect();
    detach?.();
    terminal.dispose();
  };
});
onBeforeUnmount(() => cleanup?.());
</script>

<template>
  <div
    ref="host"
    class="terminal"
    aria-label="Manual terminal"
    data-testid="agent-terminal"
    :style="{ background: settings.terminal.theme.background }"
  ></div>
</template>

<style scoped>
.terminal {
  width: 100%;
  height: clamp(200px, 42vh, 540px);
  min-width: 0;
  border-radius: 9px;
  overflow: hidden;
  padding: 5px;
}
</style>
