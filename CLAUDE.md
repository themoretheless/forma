# Forma — Claude Code Guide

Follow all live authoring rules and tooling workflows in [AGENTS.md](AGENTS.md) and the repository invariants in [docs/ROADMAP.md](docs/ROADMAP.md).

## Key Rules Summary

1. **Live Step-by-Step UI Authoring (Never Blind `.ui` Dumps)**:
   - Connect via the `forma` MCP server (configured in [.mcp.json](.mcp.json) using `node scripts/mcp-launch.mjs --code-mode`) or `forma-cli` (`npm run cli -- <subcommand>`).
   - Check `ide_status` before editing `.ui` files, keep `preview_open` (`"vector"`) and/or native window (`app_run`) active, mutate incrementally on screen (`component_insert`, `component_property`, `component_move`, `design_state_property`, staged `file_write`), and verify `diagnostics_read`, `component_tree` / `component_spacing`, and `ui_render_snapshot` after every stage.
2. **Repository Invariants**:
   - Record generator, `Runtime`, WASM export, JNI symbol, or MCP tool contract changes in [docs/refactor/MIGRATIONS.md](docs/refactor/MIGRATIONS.md).
   - Record fixed defects in [docs/refactor/BUGS.md](docs/refactor/BUGS.md) alongside a regression test.
   - Warning counts (`clippy-ratchet`, `eslint`) may only decrease; never add `allow` suppressions.
   - Rebuild WASM (`npm run build:wasm`) whenever `crates/forma/src`, `Cargo.toml`, or `Cargo.lock` changes before running `npm run gate`.
