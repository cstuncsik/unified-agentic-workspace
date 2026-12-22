<script setup lang="ts">
import { ref } from "vue";

const props = defineProps<{
  label: string;
  side: "left" | "right";
  min: number;
  max: number;
}>();
const width = defineModel<number>({ required: true });
const dragging = ref(false);
let start = 0;
let initialWidth = 0;

function startDrag(event: PointerEvent) {
  if (event.button !== 0) return;
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  start = event.clientX;
  initialWidth = width.value;
  dragging.value = true;
}

function resize(from: number, delta: number) {
  const target = from + (props.side === "left" ? delta : -delta);
  width.value = Math.min(props.max, Math.max(props.min, target));
}
</script>

<template>
  <div
    class="divider"
    :class="[side, { dragging }]"
    role="separator"
    tabindex="0"
    aria-orientation="vertical"
    :aria-label="label"
    :aria-valuenow="width"
    :aria-valuemin="min"
    :aria-valuemax="max"
    @pointerdown.prevent="startDrag"
    @pointermove="dragging && resize(initialWidth, $event.clientX - start)"
    @lostpointercapture="dragging = false"
    @keydown.left.prevent="resize(width, -12)"
    @keydown.right.prevent="resize(width, 12)"
    @keydown.home.prevent="width = min"
    @keydown.end.prevent="width = max"
  />
</template>

<style scoped>
.divider {
  position: absolute;
  inset-block: 0;
  z-index: 1;
  width: 8px;
  cursor: col-resize;
  touch-action: none;
}
.left {
  right: -4px;
}
.right {
  left: -4px;
}
.divider:is(:hover, :focus-visible, .dragging) {
  background: linear-gradient(90deg, transparent 3px, var(--accent) 3px 5px, transparent 5px);
  outline: none;
}
</style>
