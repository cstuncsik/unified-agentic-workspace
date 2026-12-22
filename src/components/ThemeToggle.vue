<script setup lang="ts">
import { Monitor, Moon, Sun } from "@lucide/vue";
import { useUiStore } from "../stores/ui";

const ui = useUiStore();
const modes = [
  { value: "system", label: "System", icon: Monitor },
  { value: "light", label: "Light", icon: Sun },
  { value: "dark", label: "Dark", icon: Moon },
] as const;
</script>

<template>
  <fieldset>
    <legend>Appearance</legend>
    <div class="themes">
      <label v-for="mode in modes" :key="mode.value">
        <input
          type="radio"
          name="theme"
          :data-testid="`theme-${mode.value}`"
          :value="mode.value"
          :checked="ui.theme === mode.value"
          @change="ui.setTheme(mode.value)"
        />
        <component :is="mode.icon" :size="17" />
        {{ mode.label }}
      </label>
    </div>
  </fieldset>
</template>

<style scoped>
fieldset {
  padding: 0;
  margin: 0;
  border: 0;
}
legend {
  font-weight: 600;
  margin-bottom: 11px;
  padding: 0;
}
.themes {
  display: flex;
  gap: 9px;
}
label {
  flex: 1;
  display: flex;
  position: relative;
  align-items: center;
  justify-content: center;
  gap: 7px;
  height: 40px;
  border: 1px solid var(--re-color-border-strong);
  border-radius: 9px;
  font-size: 13px;
  font-weight: 500;
}
label:has(input:checked) {
  color: var(--accent);
  border-color: var(--accent);
  background: var(--active);
}
label:has(input:focus-visible) {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}
input {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  margin: 0;
  opacity: 0;
  cursor: pointer;
}
</style>
