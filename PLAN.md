# Plan: Eliminate Panics in `app_core` ("Los module no puede tener panics")

- **Worktree:** `/home/agpfven/.gemini/antigravity-cli/worktrees/961e77cb-451c-47eb-9350-a32e98951820/subagent-Panic-Elimination-Planner-self-a1660956`
- **Branch:** `feat/no-panics-app-core`
- **TODO Item:** `- [ ] Los module no puede tener panics`
- **Status:** Planning / Ready for final check tomorrow
- **Merge Ordering Note:** Merge this worktree **first** (`#3 -> #2 -> #1`) because it updates `Storage` trait and `StorageConfig::build` signatures to return `anyhow::Result`, which downstream worktrees (state-file refactor, DB migration) will build on.

---

## 1. Goal & Scope

Remove all panic paths (`panic!`, `.unwrap()`, `.expect()`, `.unwrap_or_else(|_| panic!(...))`, and panicking `RefCell::borrow_mut()`) from **`app_core`** so every failure propagates as an `anyhow::Result`.

Update **`cli`** strictly at the **`app_core` call boundaries** so `cli` cleanly catches/displays errors returned by `app_core` (and restores terminal raw mode before exiting on error), without auditing internal `cli::subcommands` crossterm `.unwrap()` calls.

---

## 2. Confirmed Decisions

1. **Error Types (`Q9`) — Confirmed:**
   - Standardize on `anyhow::Result<T>` across `app_core` (and at the `cli` subcommand boundaries calling `app_core`), attaching context via `.context(...)` / `.with_context(...)`.
   - `anyhow = "1.0"` is already in the workspace and already used by `Storage::start_timer_on_task`, `Storage::end_timer_on_task`, and `data_odoo.rs`. Zero new dependencies.

2. **Scope (`Q10`) — Confirmed:**
   - **No-panics guarantee applies to `app_core` only** (24 explicit panic/unwrap/expect sites + 4 `RefCell::borrow_mut()` calls).
   - **`cli` is updated only at the boundary where it calls `app_core`**: handle `Result`s from `StorageConfig::build` and `Storage` methods, remove the `panic!()` calls in `main.rs` and `record_time_entry.rs` that currently crash on `app_core` errors, and ensure terminal raw mode is restored when returning an `app_core` error.
   - Internal crossterm `.unwrap()` calls in `cli::subcommands` are intentionally out of scope.

3. **`TimerState` Refactor (`Q11`) — Confirmed (with benefit explained below):**
   - Refactor `(TimerState, Option<i32>)` into `enum TimerState { NotStarted, Started(i32) }` (dropping `#[repr(u8)]`).
   - Can still be kept as `(TimerState, Option<i32>)` if preferred after reading the explanation below.

---

## 3. Clarifications & Remaining Open Questions

### Clarification: Why refactor `(TimerState, Option<i32>)` -> `enum TimerState { NotStarted, Started(i32) }`?
Right now `get_timer_state()` returns a tuple `(TimerState, Option<i32>)`, which allows **4** combinations even though only **2** make sense:
- `(NotStarted, None)` — valid
- `(Started, Some(id))` — valid
- `(Started, None)` — **impossible bug state**
- `(NotStarted, Some(id))` — **impossible bug state**

Because the compiler knows those 2 invalid combinations can exist, `src/cli/src/main.rs` is forced to write a catch-all `_ => panic!("The operation related to recording a time entry couldn't be identified")`.
Changing it to `enum TimerState { NotStarted, Started(i32) }` makes the 2 invalid states impossible to construct at compile time and removes that catch-all `panic!()` completely.

### Clarification: What are Clippy lints (`Q12`)?
- **Clippy** (`cargo clippy`) is Rust's official static linter — it checks your code for bugs and style rules without changing runtime behavior.
- Adding a `[lints.clippy]` section to `src/app_core/Cargo.toml` lets you tell Clippy to **fail with a hard error** if anyone ever re-introduces a panic in `app_core`:
  ```toml
  [lints.clippy]
  unwrap_used = "deny"
  expect_used = "deny"
  panic = "deny"
  todo = "deny"
  unimplemented = "deny"
  unreachable = "deny"
  ```
- Normally, `unwrap_used = "deny"` would also complain about `.unwrap()` in unit tests (`#[cfg(test)]`). Adding a tiny `src/app_core/clippy.toml` (or `src/clippy.toml`):
  ```toml
  allow-unwrap-in-tests = true
  allow-expect-in-tests = true
  ```
  keeps unit tests convenient while strictly protecting all non-test `app_core` code.
- **What about `indexing_slicing`?** That optional lint forbids `slice[i]` everywhere in favor of `slice.get(i)`. It is **recommended OFF** because `utils::levenshtein_distancia` uses `matriz[i][j]` indexing that is already provably in-bounds, and rewriting it with `.get()` hurts readability for no real gain.

### Open Question to Confirm Tomorrow
- **[OPEN - confirm tomorrow] Clippy enforcement (`Q12`):** Do you want us to add `[lints.clippy]` to `src/app_core/Cargo.toml` (denying `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `unreachable`, with test allowances via `clippy.toml`, and keeping `indexing_slicing` off)?

---

## 4. Detailed Technical Implementation Plan

### 4.1 Complete Panic Inventory in `app_core` (non-test code)
Total: **24 explicit panic/unwrap/expect sites** + **4 `RefCell::borrow_mut()` calls** (0 `todo!`, 0 `unimplemented!`, 0 `unreachable!`, 0 integer div-by-zero):

| File | Count | Exact Sites & Notes |
| --- | :---: | --- |
| `src/app_core/src/data_managing/data_odoo.rs` | 12 (+4 `borrow_mut`) | `OdooStorage::new` (L27, L34 `panic!`), `create_record` (L50 `panic!`), `modify_record` (L70, L76 `panic!`), `extract_created_id` (L95 `unwrap_or_else(panic!)`), `get_timer_state` (L163, L165 `.expect`), `get_projects` (L184 `.expect`), `get_tasks_from_project` (L215 `.expect`), `link_task_2_task` (L310 self-link `panic!`, L317 `i32::try_from` `unwrap_or_else(panic!)`); plus 4 `self.odoo_client.borrow_mut()` calls (L46, L63, L174, L201) |
| `src/app_core/src/data_managing/data_sqlite.rs` | 2 | `lock_db_mutex` (L27 `.expect` on `Mutex::lock`), `to_sqlite_id` (L32 `unwrap_or_else(panic!)`) |
| `src/app_core/src/data_managing/data_sqlite/db.rs` | 1 | `establish_connection` (L5 `unwrap_or_else(panic!)`) |
| `src/app_core/src/data_managing/data_sqlite/queries/project.rs` | 3 | `get_all_projects` (L10 `.expect`), `create_project` (L35 `.expect`), `link_task_to_project` (L51 `.expect`) |
| `src/app_core/src/data_managing/data_sqlite/queries/task.rs` | 3 | `create_task` (L33 `.expect`), `get_tasks_from_project` (L47 `Err => panic!`), `link_task_2_task` (L64 `.expect`) |
| `src/app_core/src/data_managing/data_sqlite/queries/time_entries.rs` | 3 | `find_incomplete` (L11 `.expect`), `close_time_entry` (L57–L58 two `NaiveDateTime::parse_from_str().unwrap()`) |
| `src/app_core/src/utils.rs` | 0 | `levenshtein_distancia` indexing is mathematically in-bounds by construction |

### 4.2 Step-by-Step Changes

1. **Update `Storage` trait, `TimerState`, and `StorageConfig::build`** (`src/app_core/src/data_managing.rs`)
   - Change `StorageConfig::build(self) -> anyhow::Result<Box<dyn Storage>>`.
   - Change `TimerState` to:
     ```rust
     #[derive(Debug, PartialEq, Clone, Copy)]
     pub enum TimerState {
         NotStarted,
         Started(i32),
     }
     ```
   - Update all `Storage` trait methods to return `anyhow::Result<...>`:
     - `get_timer_state(&self) -> Result<TimerState>`
     - `get_projects(&self) -> Result<Vec<(String, i64)>>`
     - `get_tasks_from_project(&self, project_id: i64) -> Result<Vec<(String, i64)>>`
     - `create_project(&self, project_name: &str) -> Result<i64>`
     - `create_task(&self, project_id: i64, task_name: &str) -> Result<i64>`
     - `start_timer_on_task(...) -> Result<()>` (unchanged)
     - `end_timer_on_task(...) -> Result<()>` (unchanged)
     - `link_task_2_task(&self, project_id: i64, task_parent_id: i64, task_child_id: i64) -> Result<()>`

2. **Eliminate panics in SQLite backend** (`src/app_core/src/data_managing/data_sqlite.rs`, `db.rs`, `queries/{project,task,time_entries}.rs`)
   - `db::establish_connection`: return `anyhow::Result<SqliteConnection>` with `.with_context(|| format!("Error connecting to {}", db_path))`.
   - `SqliteStorage::new`: return `anyhow::Result<Self>`.
   - `lock_db_mutex`: return `anyhow::Result<MutexGuard<'_, SqliteConnection>>`, mapping poison error to `anyhow!("Failed to acquire database lock (mutex poisoned)")`.
   - `to_sqlite_id`: return `anyhow::Result<i32>` via `i32::try_from(id).with_context(...)`.
   - `queries/project.rs`, `queries/task.rs`, `queries/time_entries.rs`:
     - Return `anyhow::Result<...>` from every query function with contextual error messages.
     - Replace the two `NaiveDateTime::parse_from_str(...).unwrap()` calls in `close_time_entry` with `.with_context(...)`.
     - Remove library-level `eprintln!` calls in `create_time_entry` and `close_time_entry` (caller handles output).
   - Update unit tests in `data_sqlite.rs` for `Result` returns and `TimerState::Started(id)`.

3. **Eliminate panics in Odoo backend** (`src/app_core/src/data_managing/data_odoo.rs`)
   - `OdooStorage::new`: return `anyhow::Result<Self>` with `.context(...)` on client init and authentication.
   - `create_record` -> `Result<i64>`, `modify_record` -> `Result<()>`, `extract_created_id` -> `Result<i64>`; remove library-level `eprintln!`.
   - Replace all 4 `self.odoo_client.borrow_mut()` calls with `self.odoo_client.try_borrow_mut().context("Odoo client is already borrowed")?` (or a small helper `borrow_client_mut(&self) -> Result<RefMut<'_, ...>>`).
   - `get_timer_state` -> `Result<TimerState>`, `get_projects` -> `Result<Vec<(String, i64)>>`, `get_tasks_from_project` -> `Result<Vec<(String, i64)>>`.
   - `link_task_2_task` -> `Result<()>` (`bail!` on self-link, `i32::try_from(...).with_context(...)`).
   - Update unit tests in `data_odoo.rs`: unwrap `Result`s, update `TimerState` assertions, and convert `link_task_2_task_panics_on_self_link` and `extract_created_id_panics_on_empty_multi` from `#[should_panic]` to `assert!(result.is_err())` with message checks.

4. **Update `cli` at the `app_core` error boundaries** (`src/cli/src/main.rs`, `src/cli/src/subcommands/record_time_entry.rs`, `src/cli/src/subcommands/link_tasks.rs`)
   - `src/cli/src/main.rs`:
     - Handle `config.storage.build()?` and `storage_obj.get_timer_state()?`.
     - Match `TimerState::NotStarted` and `TimerState::Started(time_entry_id)` (removing the `_ => panic!(...)` branch).
     - Remove the 3 remaining `panic!(...)` calls on subcommand errors (plus unused `panic` import) and return `Err(...)` / `?` so `main` prints the actual error chain and exits non-zero cleanly (and replace `std::process::exit(0)` with `Ok(())`).
   - `src/cli/src/subcommands/{record_time_entry,link_tasks}.rs`:
     - Change signatures of `start_record_note`, `end_record_note`, and `link_tasks` to return `anyhow::Result<()>`.
     - Add a small RAII `RawModeGuard` (`Drop` calls `let _ = disable_raw_mode();`) so any early `?` return from an `app_core` error restores the terminal cleanly before `main` prints the error.
     - Propagate every `storage.*` error with `?` (removing the 3 `panic!("Failed to ...")` arms in `record_time_entry.rs`).

5. **Optional Clippy enforcement (`[OPEN - confirm tomorrow]`)** (`src/app_core/Cargo.toml`, `src/app_core/clippy.toml`)
   - If confirmed, add `[lints.clippy]` to `src/app_core/Cargo.toml` denying `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `unreachable`, and add `src/app_core/clippy.toml` with `allow-unwrap-in-tests = true` and `allow-expect-in-tests = true`.

---

## 5. Verification Plan

1. Run `cargo test -p app_core` — verify all SQLite and Odoo unit tests (including new error-path assertions for self-link and empty create response) pass.
2. Run `cargo check --workspace --all-targets` — verify `cli` and integration tests compile cleanly against the new `app_core` signatures.
3. Run `cargo clippy -p app_core --all-targets` — verify zero panic/unwrap/expect violations in non-test `app_core` code.
4. Manual/smoke check: run `cli` with an invalid SQLite path or invalid Odoo credentials to confirm a clean error message and restored terminal instead of a panic backtrace.

---

## 6. Optional Separate Follow-Up Note (Out of Scope Here)

During the codebase audit, two real runtime panic bugs were noticed in `cli::subcommands` (`link_tasks.rs` and `record_time_entry.rs`) unrelated to `app_core`:
- **Empty selector underflow/OOB:** Pressing `Tab`/`BackTab` when `projects` or `project_tasks` is empty evaluates `selector.len() - 1` (integer underflow panic), and pressing `Enter` indexes `selector[idx]` out of bounds.
- **Cursor row-0 underflow:** `cursor::position().unwrap().1 - 1` panics if the terminal cursor is on row `0` (fixable with `.saturating_sub(1)`).

These can be fixed in a small separate PR (or alongside the planned TUI work).
