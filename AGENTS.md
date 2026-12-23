# Forma — Agent Rules & Live UI Workflow

## Core Rule: Live Step-by-Step Authoring on Screen (Never Blind File Dumps)

When creating, editing, or debugging `.ui` components, design states, or application scenes in Forma:

1. **Never edit `.ui` scenes blindly in one giant text dump.**
   - Forma Studio holds the active project in the live browser tab (`localStorage` + WebSocket bridge `.forma/bridge.json`), NOT by watching arbitrary disk files. Editing disk files alone leaves the user's open Studio screen unchanged.
   - Always work **live on screen** through the `forma` MCP server (Code Mode: `search` + `execute`) or `target/release/forma-cli` (fallback: `npm run cli -- <command>`).

2. **Connect to the live screen before touching markup:**
   - Run `ide_status` (via `forma` MCP `execute` or `forma-cli ide-status`) to verify connection to the open Studio tab.
   - If `ide_status` returns `Connection refused` or `Cannot read IDE bridge descriptor`, Forma Studio's dev server is not running (even if `.forma/bridge.json` is stale from an earlier run): start `npm run dev` as a background daemon (or `npx vite --host 127.0.0.1 --port 5174 --strictPort` if port `5173` is occupied by another app — `dev-server/mcp-bridge.js` automatically writes the live URL and token to `.forma/bridge.json`).
   - If `ide_status` returns `Open the IDE browser tab first`, open the Studio URL from `.forma/bridge.json` in the browser or ask the user to focus their Studio tab.
   - Ensure the target file and preview are visible on screen (`file_open`, `preview_open`, `preview_renderer` set to `"vector"`).
   - When working on native presentation or vector scenes, launch or keep the native window open (`app_run`) so every step hot-reloads live via `forma:vector-update` / `HotReload`.

3. **Build and edit incrementally on the canvas (step by step):**
   - Break UI changes into small, visible stages (e.g., 1: root container & grid/stack layout -> 2: header/navigation -> 3: content controls -> 4: spacing, tokens, and design states).
   - Prefer structured Studio designer tools so the user sees selection, tree updates, and live hot reload at each stage:
     - Inspect available controls and current nodes: `component_controls`, `component_tree`, `designer_tree`.
     - Mutate step by step: `component_insert` (`side: inside|first|after`), `component_property`, `component_move`, `component_duplicate`, `component_delete`, `component_declaration` (the component header: `state`, `prop`, `let`, `shortcut`, `token`, `event`, `enum`, `struct`, `style`, `i18n`, plus the `#[use]`/`#[design]` attributes; read it first with `component_declarations_read`), `file_delete` for a temporary file, `design_state_create`, `design_state_property`.
     - When creating a new `.ui` file or adding expressions/bindings not covered by `component_property`, use `file_write` (always passing `expectedContent` when updating) in logical stages rather than one unverified monolith, and keep `preview_open` pointed at the component.

4. **Verify diagnostics, layout, and pixels after EVERY stage:**
   - After each stage, check `diagnostics_read` and `ide_status` — fix any syntax, type, or unknown-property error immediately before moving to the next stage.
   - Check actual measured geometry and spacing (`component_tree`, `component_spacing`, `vector_status`) to catch zero-sized frames, clipped text, overlapping coordinates, or broken Grid/Stack tracks.
   - For runtime/embedded verification, load the scene into the embedded Forma Runtime (`ui_source_write`) and verify `ui_controls`, `ui_accessibility_tree`, and `ui_render_snapshot` (dimensions, non-zero pixel coverage, and optional `outputPath: ".forma/snapshots/<stage>.png"` to inspect the rendered PNG frame directly with `read_file`).
   - For the Studio artboard itself use `preview_snapshot` (`scale`, `outputPath`): it rasterizes the HTML preview frame on the page and the server writes the PNG, so review does not need an external browser screenshot.
   - If disk files in the repo (`studio-controls/`, `studio-ui/`, `crates/forma/controls/`, examples) also need to be persisted for Git, sync the verified source from Studio (`file_read` / `project_read`) back to the repository files AFTER live verification succeeds.

## Tooling Quick Reference

- **MCP Server (`forma`)**: Runs in **Code Mode** by default (`search` + `execute` over 62 Studio IDE + embedded Runtime tools and 3 resources: `forma://language`, `forma://ui/source`, `forma://ui/status`).
  - Discover schemas first: `search({ "domain": "design" })` or `search({ "names": ["ide_status", "component_insert", "component_property"] })`.
  - Execute multi-step pipelines with `$var` bindings: `execute({ "steps": [...] })`.
- **CLI Fallback (`forma-cli`)**: If the `forma` MCP tool is not yet loaded in the current session, invoke `/Users/themoretheless/Documents/Sources/forma/target/release/forma-cli <subcommand>` (e.g., `forma-cli ide-status`, `forma-cli search --domain design`, `forma-cli execute --json '...'`).
- **Language & Controls Reference**: Always follow [LANGUAGE.md](LANGUAGE.md) and reuse existing guideline components/tokens from `crates/forma/controls` instead of inventing unsupported CSS-like properties or cascading `style` blocks.
