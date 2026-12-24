import { defineStore } from "pinia";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { computed, onScopeDispose, ref, shallowRef, watch } from "vue";
import * as api from "../api/chat";
import { createChat, moveChat } from "../api/library";
import { useLibraryStore } from "./library";
import type { ChatChange, RecentChat, Review, Send, Turn, Update } from "../types/chat";
import type { ArtifactRef } from "../types/artifact";
import type { Integration, Limits, RunOptions } from "../types/tools";
import { chatPath } from "../utils/chatPath";
import { chatSession, type ChatSession } from "./chatSession";
import { useProvidersStore } from "./providers";

const RETRY_ACTIVITY = "Couldn’t refresh tool activity. Retrying…";

function message(e: unknown) {
  return typeof e === "string" ? e : "Couldn’t reach UAW. Reopen the desktop app to retry.";
}

function running(status?: Turn["status"] | null) {
  return status === "pending" || status === "streaming";
}

function limitsOnly(limits: Limits): RunOptions {
  return { mcp: false, delegate: false, searchId: null, limits };
}

export const useChatStore = defineStore("chat", () => {
  const providers = useProvidersStore();
  const library = useLibraryStore();
  const recents = shallowRef<RecentChat[]>([]);
  const byId = computed(() => new Map(recents.value.map((chat) => [chat.id, chat])));
  const session = shallowRef(chatSession());
  const live = new Map<string, { owner: ChatSession }>();
  const edits = new Map<string, ChatSession>();
  const state = computed(() => session.value.state);
  const current = computed({
    get: () => state.value.chat,
    set: (chat) => (state.value.chat = chat),
  });
  const path = computed(() => (current.value ? chatPath(byId.value, current.value.id) : []));
  const summary = computed(() => (current.value ? byId.value.get(current.value.id) : undefined));
  // Each selection belongs to one pending send. Never carry a server or
  // project grant into another chat or silently drop a requested budget.
  const choices = ref(
    new Map<
      string | null,
      { options: RunOptions; projectId: string | null; search: string | null; stale?: boolean }
    >(),
  );
  const toolChoice = computed({
    get() {
      const choice = choices.value.get(current.value?.id ?? null);
      const limits = state.value.limits;
      if (choice || !limits) return choice;
      // Restoring a draft must never authorize tools after a restart.
      return {
        options: limitsOnly(limits),
        projectId: summary.value?.projectId ?? null,
        search: null,
      };
    },
    set(value) {
      const id = current.value?.id ?? null;
      if (value) choices.value.set(id, value);
      else choices.value.delete(id);
      state.value.limits = value?.options.limits;
      if (state.value.text) session.value.setDraft(state.value.text);
    },
  });
  function clearTools() {
    const choice = toolChoice.value;
    if (!choice) return;
    toolChoice.value = {
      options: limitsOnly(choice.options.limits),
      projectId: summary.value?.projectId ?? null,
      search: null,
    };
  }
  function invalidateTools(
    { id, kind }: Pick<Integration, "id" | "kind">,
    projectId?: string | null,
  ) {
    for (const choice of choices.value.values()) {
      if (
        kind === "search"
          ? choice.options.searchId === id
          : choice.options.mcp && (projectId === undefined || choice.projectId === projectId)
      )
        choice.stale = true;
    }
  }
  const toolWarning = computed(() => {
    const choice = toolChoice.value;
    if (!choice) return "";
    if (choice.projectId !== (summary.value?.projectId ?? null))
      return "Project changed. Review tools and limits.";
    return choice.stale ? "Connections changed. Review tools and limits." : "";
  });
  const editing = computed(() => state.value.editing);
  const draft = computed({
    get: () => editing.value?.text ?? state.value.text,
    set(text: string) {
      if (editing.value) state.value.editing = { ...editing.value, text };
      else session.value.setDraft(text);
    },
  });
  const reviewDraft = computed(() => state.value.review && !editing.value);
  const pending = shallowRef<{ input: Send; review: Review; retry: boolean } | null>(null);
  // A one-shot attachment belongs to this composer, never to a retry, edit,
  // new chat, restored draft or follow-up. A cancelled review keeps it visible.
  const artifact = shallowRef<(ArtifactRef & { title: string; number: number }) | null>(null);
  watch(
    () => current.value?.id,
    () => (artifact.value = null),
    { flush: "sync" },
  );
  const error = computed({
    get: () => state.value.error,
    set: (text) => (state.value.error = text),
  });
  const recoveryError = computed(() => state.value.recoveryError);
  const stopping = computed(() => state.value.stopping);
  const last = computed(() => current.value?.turns.slice(-1)[0]);
  const active = computed(() =>
    !recoveryError.value && running(last.value?.status) ? last.value!.runId : null,
  );
  // Serialize quick local transitions, never the lifetime of a provider request.
  const transitioning = ref(false);
  const busy = computed(() => transitioning.value || Boolean(pending.value || active.value));
  const canRun = computed(
    () => !busy.value && !recoveryError.value && !library.reading && !toolWarning.value,
  );

  const models = computed(() =>
    providers.accounts.flatMap((account) =>
      account.models.map((model) => ({
        key: JSON.stringify([
          account.id,
          account.revision,
          account.provider,
          account.endpoint,
          model,
        ]),
        account,
        model,
      })),
    ),
  );
  const selection = computed({
    get: () => state.value.selection,
    set(key: string) {
      state.value.selection = key;
      if (state.value.text && !editing.value) session.value.setDraft(state.value.text);
    },
  });
  const selected = computed(() => models.value.find((item) => item.key === selection.value));
  const efforts = ref<string[]>([]);
  const reasoning = ref<string | null>(null);

  let initialized = false;
  watch(models, (choices) => {
    if (initialized && !last.value && !draft.value && !selection.value && choices.length === 1) {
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

  async function transition(action: () => Promise<void>) {
    if (transitioning.value || pending.value) return;
    transitioning.value = true;
    try {
      await session.value.flush();
      error.value = "";
      await action();
    } catch (e) {
      error.value = message(e);
    } finally {
      transitioning.value = false;
    }
  }

  let revision = 0;
  async function refresh() {
    const requested = ++revision;
    const chats = await api.listChats();
    if (requested === revision) {
      recents.value = chats.map((item) => {
        const turn = live.get(item.id)?.owner.state.chat?.turns.slice(-1)[0];
        return turn?.status === "streaming" ? { ...item, status: turn.status } : item;
      });
    }
  }

  // A webview reload may outlive a channel. Read the committed checkpoint
  // without reissuing any provider requests or changing a follow-up draft.
  let poll: ReturnType<typeof setTimeout> | undefined;
  onScopeDispose(() => clearTimeout(poll));

  // Following an offscreen run after a reload needs only the sidebar status.
  // A normal live channel refreshes it on completion without polling.
  // Subscribe to a stable delay, never the whole snapshot. A stream of
  // active-turn checkpoints must not keep resetting the sidebar timer.
  const activityDelay = computed(() => {
    const id = current.value?.id;
    if (recents.value.some((c) => c.activity && running(c.status))) return 400;
    return recents.value.some((c) => c.id !== id && running(c.status) && !live.has(c.id))
      ? 1000
      : 0;
  });
  watch(activityDelay, (delay, _, onCleanup) => {
    if (!delay) return;
    let stopped = false;
    let timer = setTimeout(tick, delay);
    async function tick() {
      try {
        await refresh();
      } catch {
        error.value = "Couldn’t refresh chat activity.";
      }
      if (!stopped) timer = setTimeout(tick, delay);
    }
    onCleanup(() => {
      stopped = true;
      clearTimeout(timer);
    });
  });

  function followActive() {
    clearTimeout(poll);
    const toolRun = last.value?.activity || last.value?.budget;
    if (active.value && current.value && (toolRun || !live.has(current.value.id))) {
      const owner = session.value;
      poll = setTimeout(
        async () => {
          await readSnapshot(owner);
          if (session.value === owner) followActive();
        },
        toolRun ? 300 : 500,
      );
    }
  }

  async function readSnapshot({ state }: ChatSession, afterRejection = false) {
    if (!state.chat) return;
    const run = state.chat.turns.slice(-1)[0]?.runId;
    try {
      const snapshot = await api.loadChat(state.chat.id);
      const turn = state.chat?.turns.slice(-1)[0];
      // A final command result can win the race against a checkpoint.
      if (turn?.runId !== run || !running(turn?.status)) return;
      const status = snapshot.turns.slice(-1)[0]?.status;
      if (afterRejection && running(status)) {
        state.recoveryError = "The response is still pending. Reopen UAW to recover the chat.";
        return;
      }
      state.chat = snapshot;
      if (state.error === RETRY_ACTIVITY) state.error = "";
      state.recoveryError = "";
      if (!running(status)) {
        // A terminal checkpoint can beat the IPC reply. Retire this channel
        // before the user starts a new run or switches variants.
        if (!afterRejection && live.get(snapshot.id)?.owner.state === state)
          live.delete(snapshot.id);
        void refresh().catch((e) => (state.error = message(e)));
      }
    } catch {
      const turn = state.chat?.turns.slice(-1)[0];
      if (turn?.runId !== run || !running(turn?.status)) return;
      if (!afterRejection && (turn?.activity || turn?.budget)) {
        // A transient read failure must never hide Stop on a live tool run.
        state.error = RETRY_ACTIVITY;
        return;
      }
      state.recoveryError =
        "Couldn’t verify the saved reply. Check your storage and reload this chat.";
    }
  }

  function reconnect() {
    return transition(async () => {
      await readSnapshot(session.value);
      followActive();
    });
  }

  // A worker can append to an idle chat or create a new one while the
  // desktop is open. Refresh only committed history. Restoring a session
  // here would overwrite the user's in-progress draft, model or edit.
  let workerRevision = 0;
  async function refreshWorker() {
    const ticket = ++workerRevision;
    const owner = session.value;
    const before = owner.state.chat;
    try {
      await refresh();
      if (!before || live.has(before.id) || ticket !== workerRevision) return;
      const snapshot = await api.loadChat(before.id);
      if (
        ticket !== workerRevision ||
        owner !== session.value ||
        owner.state.chat !== before ||
        live.has(before.id)
      )
        return;
      owner.state.chat = snapshot;
      followActive();
    } catch {
      if (session.value === owner && ticket === workerRevision && !error.value)
        error.value = "Couldn’t refresh background work. Reopen the chat to check its status.";
    }
  }
  if (isTauri()) {
    const subscription = listen("worker-updated", () => void refreshWorker());
    void subscription.catch(() => {
      error.value = "Couldn’t follow background work. Reopen UAW to refresh.";
    });
    onScopeDispose(
      () =>
        void subscription.then(
          (off) => off(),
          () => {},
        ),
    );
  }

  async function restore(id?: string, runId?: string) {
    const previous = session.value;
    const cached = id && (live.get(id)?.owner ?? edits.get(id));
    const next =
      cached ||
      (id ? chatSession(await api.loadChat(id)) : chatSession(null, await api.newDraft()));
    if (id && runId && !next.state.chat?.turns.some((turn) => turn.runId === runId)) {
      if (next.state.editing) throw "Finish editing before switching to another variant.";
      next.state.chat = await api.selectVariant(id, runId);
    }
    // Even a first unsent draft may have been written for a specific local
    // model. Keep its exact choice, including when an account was removed.
    if (!cached && !next.state.text) {
      const turn = next.state.chat?.turns.slice(-1)[0];
      // Never substitute another account when an existing destination was removed.
      next.state.selection = turn
        ? (models.value.find(
            ({ account, model }) =>
              account.id === turn.accountId &&
              account.provider === turn.provider &&
              account.endpoint === turn.endpoint &&
              model === turn.model,
          )?.key ?? "")
        : previous.state.selection || (models.value.length === 1 ? models.value[0].key : "");
    }
    next.state.limits ??= choices.value.get(id ?? null)?.options.limits;
    session.value = next;
    reasoning.value = null;
    followActive();
  }

  function initialize() {
    return transition(async () => {
      await Promise.all([refresh(), providers.load()]);
      await restore(recents.value.find((chat) => chat.selected)?.id);
      initialized = true;
      await library.select(current.value?.id ?? null);
    });
  }

  watch(
    () => current.value?.id,
    (id) => {
      if (initialized) void library.select(id ?? null);
    },
    { flush: "sync" },
  );

  async function navigate(id?: string, runId?: string) {
    await restore(id, runId);
    await api.selectChat(id ?? null);
    if (id) await refresh();
  }

  function open(id?: string, runId?: string) {
    return transition(() => navigate(id, runId));
  }

  async function create(projectId: string | null, temporary = false, adoptDraft = false) {
    let created: string | undefined;
    await transition(async () => {
      const id = await createChat(projectId, temporary, adoptDraft);
      // Attaching the first file gives the scratch draft a durable chat ID.
      // Move its run settings with it, including any required spending cap.
      const scratch = adoptDraft && choices.value.get(null);
      if (scratch) {
        choices.value.set(id, scratch);
        choices.value.delete(null);
      }
      await navigate(id);
      created = id;
    });
    return created;
  }

  function move(id: string, projectId: string | null) {
    return transition(async () => {
      await moveChat(id, projectId);
      await Promise.all([refresh(), library.select(current.value?.id ?? null)]);
    });
  }

  function branch(id: string, point: string | null = null) {
    return transition(async () => {
      const child = await api.branchChat(id, point);
      await navigate(child);
    });
  }

  function update(id: string, change: ChatChange) {
    return transition(async () => {
      await api.updateChat(id, change);
      if (change.kind === "delete") {
        edits.delete(id);
        choices.value.delete(id);
        if (current.value?.id === id) await restore();
      }
      await refresh();
    });
  }

  function returnResult(turn: Turn) {
    const parent = summary.value?.parentId;
    if (!parent || !turn.text || turn.inherited || running(turn.status)) return;
    return transition(async () => {
      if (edits.has(parent)) throw "Finish editing the parent message before returning a result.";
      await navigate(parent);
      session.value.setDraft([state.value.text, turn.text].filter(Boolean).join("\n\n"), true);
      await session.value.flush();
    });
  }

  function selectVariant(runId: string) {
    if (!canRun.value || editing.value || !current.value) return;
    const id = current.value.id;
    return transition(async () => {
      current.value = await api.selectVariant(id, runId);
      await refresh();
    });
  }

  function edit(turn: Turn) {
    if (!canRun.value || editing.value || turn.inherited || !current.value) return;
    state.value.editing = { runId: turn.runId, text: turn.prompt, selection: selection.value };
    edits.set(current.value.id, session.value);
  }

  function cancelEdit() {
    if (!editing.value || !current.value) return;
    edits.delete(current.value.id);
    if (state.value.text) state.value.selection = editing.value.selection;
    state.value.editing = null;
  }

  // Resolve as soon as the engine has committed the pending turn. The channel
  // and completion both close over the same owner, even after navigation.
  function send(
    input: Send,
    retry: boolean,
    review: Review | null = null,
    excluded: string[] = [],
  ) {
    const source = session.value;
    const owner = input.chatId ? source : chatSession();
    owner.state.selection = selection.value;
    // Consecutive sends can share a chat session, but never a channel.
    const channel = { owner };
    const currentChannel = () => owner.state.chat && live.get(owner.state.chat.id) === channel;
    let accepted = false;
    let started: () => void;
    const ready = new Promise<void>((resolve) => (started = resolve));

    function receive(update: Update) {
      if (accepted && !currentChannel()) return;
      const { state } = owner;
      if ("runId" in update) {
        const chat = state.chat;
        const turn = chat?.turns.slice(-1)[0];
        if (!accepted || !chat || !turn || turn.runId !== update.runId) return;
        const partial: Turn = { ...turn, status: "streaming", text: update.text };
        state.chat = { ...chat, turns: [...chat.turns.slice(0, -1), partial] };
        if (turn.status === "pending") {
          recents.value = recents.value.map((item) =>
            item.id === chat.id ? { ...item, status: partial.status } : item,
          );
        }
        return;
      }
      state.chat = update;
      if (state.error === RETRY_ACTIVITY) state.error = "";
      if (accepted) return;
      accepted = true;
      choices.value.delete(source.state.chat?.id ?? null);
      // A retry or edit can leave an independent unsent draft in this chat.
      if (!source.state.text || (!retry && !source.state.editing)) source.state.limits = undefined;
      live.set(update.id, channel);
      if (!retry) {
        if (source.state.editing) cancelEdit();
        else {
          artifact.value = null;
          source.state.text = "";
          source.state.review = false;
        }
      }
      session.value = owner;
      if (input.tools) followActive();
      if (input.chatId && excluded.length) void library.refresh();
      if (running(update.turns.slice(-1)[0]?.status))
        void refresh().catch((e) => (state.error = message(e)));
      started();
    }

    async function execute() {
      try {
        receive(await api.sendChat(input, review, excluded, receive));
        void refresh().catch((e) => (owner.state.error = message(e)));
      } catch (e) {
        if (accepted) {
          if (!currentChannel()) return;
          await readSnapshot(owner, true);
          if (!currentChannel()) return;
        }
        const target = accepted ? owner : source;
        if (!target.state.recoveryError) target.state.error = message(e);
      } finally {
        if (currentChannel()) live.delete(owner.state.chat!.id);
        started();
      }
    }
    void execute();
    return ready;
  }

  function request(retry?: Turn): Send | undefined {
    if (!selected.value || toolWarning.value) return;
    const { account, model } = selected.value;
    const attachment = !retry && !editing.value && artifact.value;
    return {
      chatId: current.value?.id ?? null,
      head: last.value?.runId ?? null,
      replace: retry?.runId ?? editing.value?.runId ?? null,
      prompt: retry?.prompt ?? draft.value,
      accountId: account.id,
      revision: account.revision,
      model,
      reasoning: reasoning.value,
      ...(attachment && {
        artifact: { artifactId: attachment.artifactId, revisionId: attachment.revisionId },
      }),
      ...(toolChoice.value && { tools: toolChoice.value.options }),
      reviewDraft: !retry && reviewDraft.value,
    };
  }

  function submit(retry?: Turn) {
    if (!canRun.value || retry?.inherited) return;
    return transition(async () => {
      const input = request(retry);
      if (!input?.prompt.trim()) return;
      const review = await api.prepareChat(input);
      if (review) pending.value = { input, review, retry: Boolean(retry) };
      else await send(input, Boolean(retry));
    });
  }

  function approve(excluded: string[], fresh: boolean) {
    if (!pending.value) return;
    const { input, review, retry } = pending.value;
    pending.value = null;
    return transition(async () => {
      if (!fresh) return send(input, retry, review, excluded);
      const clean: Send = {
        ...input,
        fresh: true,
        freshFrom: input.chatId,
        freshReplace: input.replace,
        preserveDraft: Boolean(input.replace),
        chatId: null,
        head: null,
        replace: null,
        reviewDraft: false,
      };
      delete clean.artifact;
      if (input.tools) clean.tools = limitsOnly(input.tools.limits);
      // Even without tools, an edited or retried child prompt may contain
      // delegated artifact source. Rust rechecks its origin before sending.
      if (clean.tools || clean.freshReplace) {
        const check = await api.prepareChat(clean);
        if (check) {
          pending.value = { input: clean, review: check, retry };
          return;
        }
      }
      await send(clean, retry);
    });
  }

  async function stop() {
    if (!active.value || stopping.value) return;
    const owner = state.value;
    owner.stopping = true;
    try {
      await api.stopChat(active.value);
    } catch (e) {
      owner.error = message(e);
    } finally {
      owner.stopping = false;
    }
  }

  async function prepareRestart() {
    if (busy.value || live.size || edits.size || editing.value || artifact.value)
      throw "Finish active replies, message edits and artifact attachments before restarting.";
    await session.value.flush();
  }

  return {
    prepareRestart,
    recents,
    byId,
    path,
    summary,
    current,
    draft,
    reviewDraft,
    editing,
    pending,
    artifact,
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
    toolChoice,
    clearTools,
    invalidateTools,
    toolWarning,
    efforts,
    reasoning,
    initialize,
    refreshWorker,
    refresh,
    create,
    move,
    request,
    open,
    branch,
    update,
    returnResult,
    selectVariant,
    edit,
    cancelEdit,
    submit,
    approve,
    stop,
  };
});
