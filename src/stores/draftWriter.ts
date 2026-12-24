// One in-flight write per draft. Keep the newest pending edit while SQLite is
// busy. Failed writes stay queued for the next edit or an explicit flush.
export function draftWriter<T extends object>(
  save: (value: T) => Promise<void>,
  failed: (error: unknown) => void,
) {
  let writing: Promise<void> | undefined;
  let queued: T | undefined;

  function write() {
    if (!queued || writing) return;
    const next = queued;
    queued = undefined;
    writing = save(next)
      .catch((error) => {
        failed(error);
        queued ??= next;
      })
      .finally(() => {
        writing = undefined;
        if (queued !== next) write();
      });
  }

  return {
    clear() {
      queued = undefined;
    },
    queue(value: T) {
      queued = value;
      write();
    },
    async flush() {
      write();
      while (writing) await writing;
      return !queued;
    },
  };
}
