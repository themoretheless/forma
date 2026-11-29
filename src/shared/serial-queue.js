// @ts-check
// Promise work runs in invocation order. Each caller observes its own result or rejection, while
// the internal tail recovers so one failed task cannot block work submitted afterwards.
/**
 * @returns {<T>(work: () => T | Promise<T>) => Promise<T>}
 */
export function createSerialQueue() {
  let tail = Promise.resolve();
  return work => {
    const result = tail.then(work);
    tail = result.then(
      () => {},
      () => {},
    );
    return result;
  };
}
