// @ts-check
/**
 * One record of a compile that is owed to the preview. Typing waits for a pause; a finished edit
 * (a command, a canvas gesture, an inspector field) compiles in the current microtask checkpoint.
 * `flush` pays the debt at once for whoever is about to read the compiled view. The compile itself
 * takes the record, so a direct compile never leaves a second one behind.
 *
 * @typedef {{ reset: boolean, after: Array<() => void>, prepared: any, timer: any }} PendingCompile
 * @param {{ delay?: number, host?: { setTimeout: Function, clearTimeout: Function } }} [options]
 */
export function createCompileQueue({ delay = 250, host = globalThis } = {}) {
  /** @type {PendingCompile | null} */
  let pending = null;
  let compile = () => {};

  function replace(reset, after, prepared) {
    if (pending) host.clearTimeout(pending.timer);
    pending = { reset, after, prepared, timer: undefined };
    return pending;
  }
  function flush() {
    if (!pending) return false;
    compile();
    return true;
  }

  return {
    /** @param {() => void} run the compile; it must call `take` */
    bind(run) {
      compile = run;
    },
    /** The text changed under the caret: compile once the typing pauses. */
    typed(reset = false) {
      const record = replace(reset, pending?.after ?? [], null);
      record.timer = host.setTimeout(flush, delay);
    },
    /**
     * An edit is complete. The scenario state stays, `after` runs once the new tree exists, and
     * `prepared` may carry the scene this very edit was already checked with.
     * @param {{ after?: () => void, prepared?: any }} [spec]
     */
    soon({ after, prepared = null } = {}) {
      const record = replace(
        false,
        [...(pending?.after ?? []), ...(after ? [after] : [])],
        prepared,
      );
      queueMicrotask(() => {
        if (pending === record) flush();
      });
    },
    flush,
    /** Hands the owed compile to the one that is starting. */
    take() {
      const record = pending;
      if (record) host.clearTimeout(record.timer);
      pending = null;
      return record;
    },
    cancel() {
      if (pending) host.clearTimeout(pending.timer);
      pending = null;
    },
  };
}
