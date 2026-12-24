<script setup lang="ts">
import { ref, watch } from "vue";
import { Bell, CalendarClock } from "@lucide/vue";
import type { Plan } from "../../types/automation";
import { days, repeat, weekdays } from "../../utils/automation";

const plan = defineModel<Plan>({ required: true });
const { timing, notification } = plan.value;
const frequency = ref(repeat(timing));
const zones =
  (Intl as typeof Intl & { supportedValuesOf?: (key: "timeZone") => string[] }).supportedValuesOf?.(
    "timeZone",
  ) ?? [];
watch(frequency, (value) => {
  timing.date = value === "Once" ? "" : null;
  timing.weekdays =
    value === "Once"
      ? []
      : value === "Daily"
        ? days.map((_, i) => i + 1)
        : value === "Weekdays"
          ? [...weekdays]
          : [];
});

function toggleDay(day: number) {
  timing.weekdays = timing.weekdays.includes(day)
    ? timing.weekdays.filter((item) => item !== day)
    : [...timing.weekdays, day].sort();
}

function quiet(enabled: boolean) {
  notification.quietStart = enabled ? "22:00" : null;
  notification.quietEnd = enabled ? "07:00" : null;
}
</script>
<template>
  <label
    >Automation name
    <input
      class="re-input"
      v-model="plan.name"
      aria-label="Automation name"
      required
      maxlength="100"
      placeholder="Weekday briefing"
    />
  </label>
  <label
    >Prompt
    <textarea
      class="re-textarea"
      v-model="plan.prompt"
      aria-label="Automation prompt"
      rows="3"
      required
      placeholder="Summarize the latest departures and flag changes to the morning route."
    />
  </label>
  <h3><CalendarClock :size="17" /> Schedule</h3>
  <div class="timing">
    <label
      >Repeat
      <select class="re-input" v-model="frequency" aria-label="Repeat">
        <option>Once</option>
        <option>Daily</option>
        <option>Weekdays</option>
        <option value="Weekly">Choose days</option>
      </select>
    </label>
    <label v-if="frequency === 'Once'"
      >Date
      <input type="date" v-model="timing.date" class="re-input" aria-label="Run date" required />
    </label>
    <label
      >Time
      <input type="time" v-model="timing.time" class="re-input" aria-label="Run time" required />
    </label>
    <label class="zone"
      >Time zone
      <input
        list="zones"
        v-model.trim="timing.zone"
        class="re-input"
        aria-label="Time zone"
        required
        spellcheck="false"
        placeholder="Europe/Budapest"
        autocomplete="off"
      />
      <datalist id="zones">
        <option value="UTC" />
        <option v-for="zone in zones" :key="zone" :value="zone" />
      </datalist>
    </label>
  </div>
  <div v-if="frequency === 'Weekly'" role="group" aria-label="Days of the week" class="week">
    <button
      v-for="(day, i) in days"
      :key="day"
      type="button"
      :aria-label="day"
      :aria-pressed="timing.weekdays.includes(i + 1)"
      class="re-button"
      data-variant="secondary"
      @click="toggleDay(i + 1)"
    >
      {{ day.slice(0, 3) }}
    </button>
  </div>
  <p class="hint">
    When clocks change, a repeated time runs once. A skipped time moves to the first available
    minute that day.
  </p>
  <label class="line"
    >If the computer misses a run
    <select class="re-input" v-model="timing.skipMissed" aria-label="Missed runs">
      <option :value="false">Catch up once</option>
      <option :value="true">Skip missed runs</option>
    </select>
  </label>
  <h3><Bell :size="17" />Notifications</h3>
  <label class="check">
    <input type="checkbox" v-model="notification.enabled" @change="quiet(false)" />
    Send private desktop notifications
  </label>
  <p>
    Alerts omit prompts, names and results. The computer must be on and signed in to run
    automations.
  </p>
  <template v-if="notification.enabled">
    <label class="check">
      <input
        type="checkbox"
        :checked="notification.quietStart !== null"
        @change="quiet(($event.target as HTMLInputElement).checked)"
      />
      Silence alerts during quiet hours in {{ timing.zone }}
    </label>
    <div v-if="notification.quietStart !== null" class="timing">
      <label
        >From<input type="time" class="re-input" v-model="notification.quietStart" required
      /></label>
      <label
        >Until<input type="time" class="re-input" v-model="notification.quietEnd" required
      /></label>
    </div>
  </template>
</template>
<style scoped>
.timing,
.week {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  align-items: end;
}
.timing label {
  min-width: 124px;
  flex: 1 1 120px;
  margin: 0;
}
.timing .zone {
  flex: 2 1 180px;
}
.timing input,
.timing select {
  min-width: 0;
  height: 40px;
}
.hint,
.week,
.timing,
.check {
  margin-top: 10px;
}
.week {
  gap: 5px;
}
.week button {
  padding: 0 5px;
  min-width: 34px;
  flex: 1;
  font-size: 13px;
}
.week [aria-pressed="true"] {
  border-color: var(--accent);
  background: var(--active);
  color: var(--accent);
}
</style>
