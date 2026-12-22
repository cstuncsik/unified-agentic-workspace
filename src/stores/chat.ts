import { defineStore } from "pinia";
import { computed, onScopeDispose, ref, shallowRef, watch } from "vue";
import * as api from "../api/chat";
import type { Chat, RecentChat, Review, Send, Turn, Update } from "../types/chat";
import { useProvidersStore } from "./providers";

export const useChatStore = defineStore("chat", () => {
  const providers = useProvidersStore();
  const recents = shallowRef<RecentChat[]>([]);
  const current = shallowRef<Chat | null>(null);
  const draft = ref("");
  const editing = shallowRef<{ runId: string; previous: string } | null>(null);
  const pending = shallowRef<{ input: Send; review: Review; retry: boolean } | null>(null);
  const error = ref("");
  const recoveryError = ref("");
  const working = ref(false);
  const stopping = ref(false);
  const last = computed(() => current.value?.turns.slice(-1)[0]);
  const active = computed(() =>
    !recoveryError.value && (last.value?.status === "pending" || last.value?.status === "streaming")
      ? last.value.runId
      : null,
  );
  const busy = computed(() => working.value || Boolean(pending.value || active.value));

  const canRun = computed(() => !busy.value && !recoveryError.value);

  const models = computed(() =>
    providers.accounts.flatMap((account) =>
      account.models.map((model) => ({
        key: JSON.stringify([account.id, account.provider, account.endpoint, model]),
        account,
        model,
      })),
    ),
  );
  const selection = ref("");
  const selected = computed(() => models.value.find((item) => item.key === selection.value));
  const efforts = ref<string[]>([]);
  const reasoning = ref<string | null>(null);

  // A first connection can preselect its sole model. A removed account/model
  // must never move an existing conversation to a different destination.
  let initialized = false;
  watch(models, (choices) => {
    if (initialized && !current.value && !selection.value && choices.length === 1) {
      selection.value = choices[0].key;
    }
  });
  watch(
    () => selected.value?.key,
    async (_, __, onCleanup) => {
      const choice = selected.value;
      efforts.value = [];
      reasoning.value = null;
      if (!choice) return;
      let stale = false;
      onCleanup(() => (stale = true));
      try {
        const options = await api.reasoningOptions(choice.account.provider, choice.model);
        if (!stale) efforts.value = options;
      } catch {
        if (!stale)
          error.value = "Couldn’t load reasoning options. The model default will be used.";
      }
    },
  );

  async function perform(action: () => Promise<void>) {
    if (busy.value) return;
    working.value = true;
    error.value = "";
    try {
      await action();
    } catch (e) {
      error.value =
        typeof e === "string" ? e : "Couldn’t reach UAW. Reopen the desktop app to retry.";
    } finally {
      working.value = false;
    }
  }

  // A webview reload may outlive the IPC channel of an in-flight request.
  // Read persisted snapshots only. Never attempt to send a replacement.
  let poll: ReturnType<typeof setTimeout> | undefined;
  onScopeDispose(() => clearTimeout(poll));
  function followActive() {
    if (active.value) poll = setTimeout(readSnapshot, 500);
  }

  async function readSnapshot(afterRejection = false) {
    if (!current.value) return;
    try {
      const snapshot = await api.loadChat(current.value.id);
      const status = snapshot.turns.slice(-1)[0]?.status;
      if (afterRejection && (status === "pending" || status === "streaming")) {
        recoveryError.value = "The response is still pending. Reopen UAW to recover the chat.";
        return;
      }
      current.value = snapshot;
      recoveryError.value = "";
      followActive();
    } catch {
      // Keep the last visible text. A failed read must neither hide the
      // problem behind a spinner nor lock the user in this conversation.
      recoveryError.value =
        "Couldn’t verify the saved reply. Check your storage and reload this chat.";
    }
  }

  function reconnect() {
    if (recoveryError.value) return perform(() => readSnapshot());
  }

  function restore(chat: Chat) {
    recoveryError.value = "";
    current.value = chat;
    const turn = last.value;
    selection.value =
      models.value.find(
        ({ account, model }) =>
          account.id === turn?.accountId &&
          account.provider === turn.provider &&
          account.endpoint === turn.endpoint &&
          model === turn.model,
      )?.key ?? "";
    followActive();
  }

  function initialize() {
    return perform(async () => {
      const [list] = await Promise.all([api.listChats(), providers.load()]);
      recents.value = list;
      if (list.length) restore(await api.loadChat(list[0].id));
      else if (models.value.length === 1) selection.value = models.value[0].key;
      initialized = true;
    });
  }

  function open(id?: string) {
    return perform(async () => {
      if (id) restore(await api.loadChat(id));
      else {
        current.value = null;
        recoveryError.value = "";
      }
      draft.value = "";
      editing.value = null;
    });
  }

  function selectVariant(runId: string) {
    return perform(async () => {
      if (!current.value || editing.value || recoveryError.value) return;
      current.value = await api.selectVariant(current.value.id, runId);
      recents.value = await api.listChats();
    });
  }

  function edit(turn: Turn) {
    if (!canRun.value || editing.value) return;
    editing.value = { runId: turn.runId, previous: draft.value };
    draft.value = turn.prompt;
  }

  function cancelEdit() {
    if (!editing.value) return;
    draft.value = editing.value.previous;
    editing.value = null;
  }

  async function send(
    input: Send,
    retry: boolean,
    review: Review | null = null,
    excluded: string[] = [],
  ) {
    let accepted = false;
    function update(chat: Update) {
      if ("runId" in chat) {
        if (!accepted || !current.value || last.value?.runId !== chat.runId) return;
        const turn: Turn = { ...last.value, status: "streaming", text: chat.text };
        current.value = { ...current.value, turns: [...current.value.turns.slice(0, -1), turn] };
        return;
      }
      current.value = chat;
      // Wait for persistence before clearing the submitted text. Subsequent
      // streaming snapshots must leave a newly typed follow-up alone.
      if (accepted) return;
      accepted = true;
      const preview = Array.from(chat.turns[0].prompt).slice(0, 80).join("");
      recents.value = [
        { id: chat.id, preview },
        ...recents.value.filter(({ id }) => id !== chat.id),
      ];
      if (!retry) {
        if (editing.value) cancelEdit();
        else draft.value = "";
      }
    }
    try {
      update(await api.sendChat(input, review, excluded, update));
    } catch (e) {
      if (accepted) await readSnapshot(true);
      if (!recoveryError.value) throw e;
      return;
    }
    recents.value = await api.listChats();
  }

  function submit(retry?: Turn) {
    if (!canRun.value) return;
    return perform(async () => {
      const prompt = retry?.prompt ?? draft.value;
      if (!selected.value || !prompt.trim()) return;
      const { account, model } = selected.value;
      const input: Send = {
        chatId: current.value?.id ?? null,
        head: last.value?.runId ?? null,
        replace: retry?.runId ?? editing.value?.runId ?? null,
        prompt,
        accountId: account.id,
        revision: account.revision,
        model,
        reasoning: reasoning.value,
      };
      const review = await api.prepareChat(input);
      if (review) pending.value = { input, review, retry: Boolean(retry) };
      else await send(input, Boolean(retry));
    });
  }

  function approve(excluded: string[], fresh: boolean) {
    if (!pending.value) return;
    const { input, review, retry } = pending.value;
    pending.value = null;
    return perform(() =>
      fresh
        ? send({ ...input, chatId: null, head: null, replace: null }, retry)
        : send(input, retry, review, excluded),
    );
  }

  async function stop() {
    if (!active.value || stopping.value) return;
    stopping.value = true;
    try {
      await api.stopChat(active.value);
    } catch (e) {
      error.value =
        typeof e === "string" ? e : "Couldn’t reach UAW. Reopen the desktop app to retry.";
    } finally {
      stopping.value = false;
    }
  }

  return {
    recents,
    current,
    draft,
    editing,
    pending,
    error,
    recoveryError,
    reconnect,
    canRun,
    active,
    busy,
    stopping,
    models,
    selection,
    selected,
    efforts,
    reasoning,
    initialize,
    open,
    selectVariant,
    edit,
    cancelEdit,
    submit,
    approve,
    stop,
  };
});
