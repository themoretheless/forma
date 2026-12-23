// @ts-check
/** Whether the dev server reported a vector window that already owns its scene. */
export const nativeWindowOpen = status => status === 'starting' || status === 'running';
