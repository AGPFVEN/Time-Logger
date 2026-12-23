# State File Refactor Plan (`cualquier_nombre.txt` → JSON in XDG State Dir)

- **Worktree:** `/home/agpfven/.gemini/antigravity-cli/worktrees/961e77cb-451c-47eb-9350-a32e98951820/subagent-State-File-Refactor-Planner-self-23d6301d`
- **Branch:** `feat/json-state-file`
- **Status:** `Planning / Ready for final check tomorrow`

---

## Goal & Scope

Implement the TODO item from `docs/TODO.md`:
```markdown
- [ ] Mejorar cualquier_cosa.txt a algo más serio
    - [ ] Usar json
    - [ ] Cambiar ubicación
```

**Current state:**
- In code, the file is actually named `cualquier_nombre.txt` (`TIMER_STATE_FILE` in `src/app_core/src/data_managing/data_odoo.rs`).
- Only `OdooStorage` uses a local state file (`SqliteStorage` tracks active timers directly via incomplete rows in `time_entries`).
- Currently written relative to the current working directory (CWD) as 5 newline-delimited lines (`project_name`, `task_name`, `start_time`, `project_id`, `time_entry_id`), which breaks when running the CLI from different directories, pollutes folders, and breaks if names contain newlines.

**Scope:**
- Refactor `OdooStorage` timer state persistence to pretty-printed JSON stored in an XDG state directory (with optional `config.toml` override), using atomic writes and `anyhow::Result`-based error handling.
- Update unit tests, example config, and docs.

---

## Confirmed Decisions

1. **Optional `config.toml` override (Q6 — Confirmed):**
   - Add an optional `state_file: Option<PathBuf>` (`#[serde(default)]`) field under `[storage.odoo]` in `config.toml`.
   - When omitted, fall back to the default XDG state path.
2. **Platform support (Q7 — Confirmed):**
   - Linux-only for now, using pure `std::env` (`XDG_STATE_HOME` → `HOME/.local/state`) with zero new crate dependencies (no `dirs` crate).
   - Keep path resolution encapsulated in a small helper so cross-platform support can be added trivially later if needed.
3. **Backwards compatibility / migration (Q8 — Confirmed):**
   - No backwards-compatible parser or automatic migration for legacy `cualquier_nombre.txt`. Active timer state is ephemeral; users finish any active timer before switching.
4. **Filename & JSON schema (Approved):**
   - Filename: `active_timer.json` (pretty-printed with `serde_json::to_string_pretty`).
   - Include schema `version: 1`, `task_id` (already available in `start_timer_on_task`), and RFC 3339 `start_time` with timezone offset (`chrono::DateTime<FixedOffset>`) by enabling `chrono`'s `serde` feature (no new crate).
5. **Atomic writes & corruption handling (Approved):**
   - Auto-create parent directories with `fs::create_dir_all`.
   - Write atomically via a sibling temp file + `fs::rename` so crashes never leave truncated/corrupt JSON.
   - Never silently delete a corrupt or unrecognized state file; return a clear contextual error containing the file path so an active Odoo `time_entry_id` isn't silently lost.
6. **Test isolation (Approved):**
   - Pass `state_file: Option<PathBuf>` into `OdooStorage::new(...)` (or provide a test/custom constructor) so tests always use isolated temp paths (`std::env::temp_dir()`) and never touch real user state or CWD.

---

## Clarifications & Remaining Open Questions

### 1. Default Folder Name Inside `$XDG_STATE_HOME` — `[OPEN - quick confirm tomorrow]`
- **Question raised:** *"Wouldn't it be better to use `$XDG_STATE_HOME/.time-logger/active_timer.json`?"*
- **XDG Convention Explanation:**
  - A leading dot (`.time-logger`) is used directly inside `$HOME` (`~/.time-logger`) solely to hide dotfiles/folders from `ls` and file managers.
  - Inside `$XDG_STATE_HOME` (which defaults to `~/.local/state`), the `.local` directory is **already hidden**. Following the XDG Base Directory Specification, apps omit the leading dot inside XDG directories (e.g., `~/.local/state/nvim`, `~/.local/state/wireplumber`, `~/.local/state/bash`).
  - Using `$XDG_STATE_HOME/time-logger/active_timer.json` avoids double-hiding the folder when someone inspects `~/.local/state/`.
- **Options to confirm tomorrow:**
  - **Recommended (XDG standard):** `$XDG_STATE_HOME/time-logger/active_timer.json` (fallback: `$HOME/.local/state/time-logger/active_timer.json`).
  - **Alternative (dot-prefixed):** `$XDG_STATE_HOME/.time-logger/active_timer.json` (fallback: `$HOME/.local/state/.time-logger/active_timer.json`).

---

## Cross-Worktree Coordination Notes

1. **Panic Elimination Worktree (`anyhow::Result`, zero panics):**
   - `app_core` is standardizing on `anyhow::Result` with no `.unwrap()`, `.expect()`, or `panic!()` in library code.
   - All **new and refactored** functions in `data_odoo.rs` (path resolution, JSON serialization/deserialization, atomic write, read/remove helpers, constructor path setup) must return `anyhow::Result<T>` with descriptive `.with_context(...)` messages and **zero** `.unwrap()` / `.expect()` / `panic!()`.
   - Note: `OdooStorage::get_timer_state(&self)` currently implements the existing `Storage::get_timer_state(&self) -> (TimerState, Option<i32>)` trait signature. Keep internal logic in a panic-free `read_timer_state(&self) -> anyhow::Result<Option<TimerFileState>>` helper so that when the Panic Elimination worktree changes `Storage::get_timer_state` to return `Result`, adapting `data_odoo.rs` is a 1-line change with no merge pain.
2. **DB Migration Worktree (`StorageConfig` in `data_managing.rs`):**
   - `StorageConfig` in `src/app_core/src/data_managing.rs` will also be extended to a dual-backend configuration format by the DB Migration worktree.
   - Keep the `[storage.odoo]` schema change minimal and additive (`#[serde(default)] state_file: Option<PathBuf>` on the `Odoo` config struct/variant) so merging with the dual-backend refactor is clean and conflict-minimal.

---

## Detailed Technical Implementation Plan

### 1. Files to Modify
| File | Planned Changes |
|---|---|
| `src/app_core/Cargo.toml` | Enable `features = ["serde"]` on `chrono = { version = "0.4.42", features = ["serde"] }`. |
| `src/app_core/src/data_managing.rs` | Add `#[serde(default)] state_file: Option<PathBuf>` to `StorageConfig::Odoo` and pass it into `OdooStorage::new(...)`. |
| `src/app_core/src/data_managing/data_odoo.rs` | Implement XDG path resolution, JSON `TimerFileState` struct + version validation, atomic write helper, update `OdooStorage` methods, remove `cualquier_nombre.txt` constant & stale TODOs, update/expand unit tests. |
| `config.toml` | Add commented example `# state_file = "/custom/path/active_timer.json"` under `[storage.odoo]`. |
| `docs/readme.md` | Document default XDG state path and optional `state_file` override under `[storage.odoo]`. |
| `docs/TODO.md` | Check off the `Mejorar cualquier_cosa.txt` item and its sub-items once implemented and verified. |

### 2. JSON Schema & Struct Design
```rust
const TIMER_STATE_SCHEMA_VERSION: u32 = 1;
const TIMER_STATE_FILENAME: &str = "active_timer.json";
const APP_STATE_DIR_NAME: &str = "time-logger"; // pending final confirm vs ".time-logger"

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct TimerFileState {
    version: u32,
    project_id: i64,
    project_name: String,
    task_id: i64,
    task_name: String,
    time_entry_id: i32,
    start_time: DateTime<FixedOffset>,
}
```

Example serialized `active_timer.json`:
```json
{
  "version": 1,
  "project_id": 20,
  "project_name": "New Project",
  "task_id": 30,
  "task_name": "Write tests",
  "time_entry_id": 400,
  "start_time": "2026-12-23T21:47:57+01:00"
}
```

**Parsing & Validation Rules:**
- Deserialize with `serde_json::from_str::<TimerFileState>(content)` wrapped with `.with_context(|| format!("Failed to parse timer state file '{}'", path.display()))`.
- Check `state.version == TIMER_STATE_SCHEMA_VERSION`; return an `anyhow::Error` with the found vs expected version and file path on mismatch.
- Compute elapsed duration in `end_timer_on_task` using timezone-aware timestamps:
  `Local::now().fixed_offset().signed_duration_since(state.start_time).num_minutes() as f64 / 60.0` (immune to DST jumps / timezone shifts).

### 3. Path Resolution Design
Implement a pure, testable helper:
```rust
fn resolve_default_state_file_with<F>(get_env: F) -> Result<PathBuf, Error>
where
    F: Fn(&str) -> Option<String>,
```
- Logic:
  1. If `XDG_STATE_HOME` is set and non-empty (and is an absolute path per XDG spec): `<XDG_STATE_HOME>/<APP_STATE_DIR_NAME>/active_timer.json`.
  2. Otherwise, if `HOME` is set and non-empty: `<HOME>/.local/state/<APP_STATE_DIR_NAME>/active_timer.json`.
  3. Otherwise, return `Err(anyhow!("Cannot resolve default state file path: neither XDG_STATE_HOME nor HOME is set"))` (no panic).
- `default_state_file_path() -> Result<PathBuf, Error>` delegates to `resolve_default_state_file_with(|k| std::env::var(k).ok())`.
- If `state_file: Some(path)` is configured in `config.toml`, use it directly (resolving parent dirs on write).

### 4. Atomic Write Design
Implement `write_timer_state_atomic(path: &Path, state: &TimerFileState) -> Result<(), Error>`:
1. Serialize `state` via `serde_json::to_string_pretty(state)` (plus trailing newline for clean CLI inspection).
2. Ensure parent directory exists: if `let Some(parent) = path.parent()` and `!parent.as_os_str().is_empty()`, call `fs::create_dir_all(parent)`.
3. Build a sibling temporary path in the same directory (same filesystem so `rename` is atomic), e.g., `.<filename>.tmp.<pid>.<nanos>`.
4. Write bytes to the temp file (ideally `File::create` + `write_all` + `sync_all` to ensure durability).
5. Call `fs::rename(&tmp_path, path)`. If writing or renaming fails, best-effort `let _ = fs::remove_file(&tmp_path);` before returning the error with path context.

### 5. Reading & Lifecycle Details
- `read_timer_state(&self) -> Result<Option<TimerFileState>, Error>`:
  - Match `fs::read_to_string(&self.state_file)`:
    - `Err(e) if e.kind() == io::ErrorKind::NotFound` → `Ok(None)` (avoids TOCTOU `exists()` + `read` race).
    - `Err(e)` → `Err(Error::new(e).context(...))`.
    - `Ok(content)` → `parse_timer_state(&content)` → `Ok(Some(state))`.
- `start_timer_on_task(...)`:
  - Consider guarding against overwriting an already-active state file (or fail cleanly if `self.state_file.exists()` before creating an Odoo record) — prevents orphaned Odoo entries.
  - Capture `Local::now().fixed_offset()`, create Odoo record, then `write_timer_state_atomic(&self.state_file, &state)?`.
- `end_timer_on_task(...)`:
  - Read via `read_timer_state()?`, error if `None` ("does not exist").
  - Verify `state.time_entry_id == *entry_to_close_id`.
  - Compute duration, update Odoo record, then `fs::remove_file(&self.state_file)` with context.

### 6. Test Isolation & Verification Plan
- **Test isolation:**
  - All tests in `data_odoo.rs` pass isolated temp paths under `std::env::temp_dir()` (with `.json` extension and cleanup) and never read/write `$HOME`, `$XDG_STATE_HOME`, or CWD.
  - Path resolution tests call `resolve_default_state_file_with(...)` with mock closures (no global `std::env::set_var` races across parallel tests).
- **Unit tests to add/update in `src/app_core/src/data_managing/data_odoo.rs`:**
  1. Update existing E2E & unit tests (`unique_state_path` → `.json`, `format_timer_state` → JSON struct).
  2. JSON round-trip test including special characters, quotes, Unicode, and newlines in `project_name` and `task_name`.
  3. Validation error tests: invalid/corrupt JSON, missing required fields, unsupported `version` (e.g., `version: 99`), invalid `start_time`.
  4. Atomic write & nested parent directory auto-creation test (verifying final file exists, valid JSON, and no leftover `.tmp` files in parent dir).
  5. Path resolution tests: `XDG_STATE_HOME` set, `XDG_STATE_HOME` unset/empty/relative with `HOME` set, neither set returns `Err`.
  6. `StorageConfig` TOML deserialization test: `[storage.odoo]` without `state_file` (`None`) and with `state_file = "/tmp/custom.json"` (`Some(...)`).
- **Verification commands (once implementation begins):**
  ```bash
  cd src && cargo test -p app_core
  cd src && cargo check --workspace
  ```
