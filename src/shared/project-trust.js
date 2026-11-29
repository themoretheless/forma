// @ts-check
// Trust in the open project for this Studio session. Building or running the project's own Rust
// (a Cargo run, a typed form window, src/design.rs) executes its code on this machine, so each of
// those paths asks once per session and project; switching projects revokes it. Only a person at
// the Studio can grant it: MCP commands check it and refuse, they never prompt.

export const TRUST_PROMPT =
  'Доверять этому проекту в текущей сессии? Studio будет собирать и запускать его Rust-код ' +
  '(src/*.rs, сценарии сборки Cargo) на этой машине, а src/design.rs выполнять в песочнице ОС.';

export const TRUST_REQUIRED =
  'Запуск Rust-кода проекта требует подтверждения доверия в Studio: запустите его один раз ' +
  'кнопкой в Studio';

/** @param {(message: string) => boolean} confirm */
export function createProjectTrust(confirm) {
  let granted = false;
  return {
    /** Whether a person has trusted the open project in this session. */
    granted: () => granted,
    /** Asks the person unless already trusted; returns whether the project is trusted now. */
    request() {
      if (!granted) granted = Boolean(confirm(TRUST_PROMPT));
      return granted;
    },
    revoke() {
      granted = false;
    },
  };
}
