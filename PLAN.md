# Database Migration Plan (`SQLite <-> Odoo`)

- **Worktree Path:** `/home/agpfven/.gemini/antigravity-cli/worktrees/961e77cb-451c-47eb-9350-a32e98951820/subagent-DB-Migration-Planner-self-34b0ad7b`
- **Branch:** `feat/db-migration`
- **Status:** Planning / Ready for final check tomorrow
- **Assigned TODO Item:**
  ```markdown
  - [ ] Hacer migración a base de datos
      - [ ] De Sqlite a Odoo
      - [ ] De Odoo a Sqlite
  ```

---

## Goal & Scope

Implement bidirectional database migration (`SQLite -> Odoo` and `Odoo -> SQLite`) via a new CLI `migrate` subcommand backed by a shared `app_core::migration` pipeline.

- **In scope (active entities in both backends):**
  - **Projects** (`projects` <-> `project.project`)
  - **Tasks** & project associations (`tasks` + `project_task_dependencies` <-> `project.task`)
  - **Task parent–child links** (`task_task_dependencies` <-> `project.task.parent_id`)
  - **Time entries** (`time_entries` <-> `account.analytic.line`)
- **Out of scope (for now):**
  - Unused SQLite tables (`tags`, `task_tags`, `project_tags`, `task_statuses`, `project_statuses`) and intricate metadata fields such as `created_at`/`create_date` or `updated_at`. The intermediate DTOs will remain extensible for future additions.

---

## Confirmed Decisions

1. **Single `config.toml` supporting both backends (Q1 — Confirmed):**
   - Extend `[storage]` configuration so both `[storage.sqlite]` and `[storage.odoo]` can coexist in a single `config.toml`, with an optional `active = "sqlite" | "odoo"` field.
   - **Backward compatibility:** If only one backend block is present, existing subcommands (`record`, `link`) use it automatically without requiring `active`. When both are present, `active` selects the default backend for `record`/`link`, while `migrate` uses both.
   - **Cross-worktree note:** `[storage.odoo]` will also include an optional `state_file` field from the State File Refactor worktree — keep the `OdooConfig` struct aligned with that field.

2. **Fields to sync (Q2 — Confirmed):**
   - Sync core domain fields: project names, task titles, project–task links, task parent–child links, and time entry `date`, `duration`, and `description`.
   - Skip intricate metadata fields like `created_at` / `create_date` (let the target backend populate its own creation timestamps).

3. **SQLite target table (`time_entries`) (Q3 — Clarified & Confirmed):**
   - **Explicit clarification:** `Odoo -> SQLite` writes time entries into SQLite's **existing `time_entries` table** (not a new or separate `timesheets` table; "timesheets" was only referring to Odoo's `account.analytic.line` records).

4. **Closed Odoo tasks (Q4 — Confirmed):**
   - Export closed Odoo tasks (`is_closed = true`, `active = true`) **by default** during `Odoo -> SQLite` migration so historical `account.analytic.line` entries linked to closed tasks are preserved rather than orphaned.
   - Optionally support `--include-archived` for `active = false` records if needed.

5. **No panics in `app_core` (Cross-worktree standard):**
   - Aligned with the Panic Elimination worktree, all new `app_core::migration` code and supporting backend export/import methods must return `anyhow::Result<T>` with **zero `.unwrap()`, `.expect()`, or `panic!()`** in non-test code.

---

## Clarifications & Remaining Open Questions (For Final Check Tomorrow)

1. **Taskless Odoo `account.analytic.line` entries (`project_id` set, `task_id = false`) when writing into SQLite `time_entries`:**
   - In Odoo, a time entry (`account.analytic.line`) can belong to a project without referencing a task (`task_id = false`).
   - In SQLite, `time_entries.task_id` has a `NOT NULL` foreign key constraint referencing `tasks(id)`.
   - **Decision to confirm tomorrow:**
     - **(a) Recommended:** Skip taskless Odoo entries and emit a clear warning in the migration report.
     - **(b) Alternative:** Auto-create a fallback task (e.g. `"_unassigned"`) under that project and attach those `time_entries` rows to it.

2. **Re-run / deduplication strategy on non-empty targets (Proposed Default — confirm if any change wanted):**
   - **Proposed default:**
     - Reuse existing target **Projects** by exact `name`.
     - Reuse existing target **Tasks** by `(target_project_id, title)`.
     - Make **task links** idempotent (`INSERT OR IGNORE` in SQLite; skip Odoo `write` if `parent_id` already matches).
     - Deduplicate **time entries** by exact `(target_task_id, date, duration, description)` match, with a `--no-dedup-entries` CLI escape hatch when legitimate duplicate entries on the same day/task should all be copied.
   - Confirm tomorrow whether this default works or if you prefer requiring an empty target (`--merge` opt-in) or a persistent ID-mapping table.

---

## Detailed Technical Implementation Plan

### 1. Critical Prerequisite — Fix SQLite Schema Bug (`project_task_dependencies`)
- **Bug found in `migrations/sqlite/2026-07-20-062223-0000_project_task_dependencies/up.sql`:**
  ```sql
  CONSTRAINT no_self_loop CHECK (project_id <> task_id)
  ```
  This check constraint was copied from `task_task_dependencies` and erroneously forbids `project_id == task_id`. In a fresh SQLite DB, migrating the 1st project (`id = 1`) and its 1st task (`id = 1`) will immediately fail with a `CHECK constraint failed` error.
- **Fix:** Add a new Diesel migration under `migrations/sqlite/` (and matching `migrations/postgres/` per `new_migration.sh`) that rebuilds `project_task_dependencies` without the `CHECK (project_id <> task_id)` constraint while preserving `PRIMARY KEY (project_id, task_id)` and foreign keys with `ON DELETE CASCADE`.

### 2. Dual-Backend Configuration (`src/app_core/src/data_managing.rs` & `config.toml`)
- Refactor `StorageConfig` to support:
  ```toml
  [storage]
  active = "odoo" # optional when only one backend is defined

  [storage.odoo]
  url = "http://..."
  db = "testing"
  username = "admin"
  token = "..."
  # state_file = "..." # optional, aligned with State File Refactor worktree

  [storage.sqlite]
  database_url = "./testing.db"
  ```
- Define concrete config structs (`SqliteConfig`, `OdooConfig`) and an enum `StorageBackendKind { Sqlite, Odoo }`.
- Provide helpers:
  - `StorageConfig::build_active(&self) -> Result<Box<dyn Storage>>` (for `record` and `link`; works seamlessly with single-backend configs without `active`).
  - `StorageConfig::build_sqlite(&self) -> Result<SqliteStorage>` and `StorageConfig::build_odoo(&self) -> Result<OdooStorage>` (for `migrate`).

### 3. Shared Migration Pipeline (`src/app_core/src/migration.rs`)
- Keep the live-tracking `Storage` trait focused on timer operations; do **not** bloat it with bulk export/import methods.
- Define backend-agnostic intermediate DTOs:
  - `MigrationDataset`:
    - `projects: Vec<MigrationProject>` (`source_id: i64`, `name: String`)
    - `tasks: Vec<MigrationTask>` (`source_id: i64`, `project_source_id: Option<i64>`, `title: String`)
    - `task_links: Vec<MigrationTaskLink>` (`parent_source_id: i64`, `child_source_id: i64`)
    - `time_entries: Vec<MigrationTimeEntry>` (`source_id: i64`, `task_source_id: Option<i64>`, `project_source_id: Option<i64>`, `date: NaiveDate`, `start_time: Option<NaiveDateTime>`, `end_time: Option<NaiveDateTime>`, `duration_seconds: i32`, `description: Option<String>`)
- Define migration traits:
  - `MigrationSource::export_dataset(&self, opts: &MigrationOptions) -> anyhow::Result<MigrationDataset>`
  - `MigrationTarget::import_dataset(&self, dataset: &MigrationDataset, opts: &MigrationOptions) -> anyhow::Result<MigrationReport>`
- Define `MigrationOptions`:
  - `dry_run: bool`
  - `skip_active: bool` (default `false`: fail fast if an active/incomplete timer is detected in the source)
  - `include_archived: bool` (default `false`; closed Odoo tasks `is_closed = true` ARE included by default)
  - `dedup_entries: bool` (default `true`, toggled off via `--no-dedup-entries`)
- Define `MigrationReport`:
  - Counts for `projects`, `tasks`, `task_links`, `time_entries` (`created`, `reused`, `skipped`)
  - `warnings: Vec<String>` (e.g., multi-parent SQLite tasks flattened to single `parent_id` in Odoo, multi-project SQLite tasks, skipped orphan/taskless entries)
- Orchestrator `migrate(source, target, opts) -> anyhow::Result<MigrationReport>`:
  1. Export dataset from `source` (checking active timer guard first).
  2. Validate dataset & collect upfront warnings (orphan tasks, multi-parent tasks, etc.).
  3. If `opts.dry_run`, return preview `MigrationReport` without writing to `target`.
  4. Otherwise call `target.import_dataset(&dataset, opts)`.

### 4. Entity Mapping Rules

| Entity / Field | `SQLite -> Odoo` | `Odoo -> SQLite` |
|---|---|---|
| **Projects** | Export all rows from `projects`. Reuse existing Odoo `project.project` by exact `name` or create. | `search_read` `project.project` (`active = true`, or all if `--include-archived`). Reuse existing SQLite `projects` row by exact `name` or insert. |
| **Tasks** | Export `tasks` joined with `project_task_dependencies`. If a task links to multiple projects, map to the first project and emit a warning; if linked to 0 projects, skip with warning. | `search_read` `project.task` (`project_id != false`, including `is_closed = true`). Insert into `tasks` + `project_task_dependencies`, reusing existing `(project_id, title)`. |
| **Task Links** | Export `task_task_dependencies`. Two-pass import: create all tasks first, then `write` `parent_id` on child task. If a SQLite child has multiple parents, link the first and emit a warning for extras. | Read `parent_id` from exported `project.task` records. Insert `(mapped_parent_id, mapped_child_id)` into `task_task_dependencies` (`INSERT OR IGNORE`, skipping self-links or missing parents with warning). |
| **Time Entries** | Export `time_entries`. If `end_time IS NULL`: fail unless `--skip-active` (then skip). Pass `"date"` from `start_time`'s `YYYY-MM-DD`, `"unit_amount"` as `duration_seconds as f64 / 3600.0` (fallback to `end_time - start_time` if `duration` is NULL), and `"name"` as description or `"/"` if empty/`None`. | `search_read` `account.analytic.line` filtered by `["project_id", "!=", false]`. If active timer exists in local state file: fail unless `--skip-active` (then exclude that line). Write into SQLite **`time_entries`**: `duration = (unit_amount * 3600.0).round() as i32`, `start_time = "{date} 00:00:00"`, `end_time = start_time + duration` (non-null so `find_incomplete()` never treats migrated rows as active timers), `description = name` (treating `"/"` as `None` or preserving as `Some`). Handle `task_id = false` per Q1 above. |

### 5. Atomicity & Error Handling
- **`Odoo -> SQLite`:** Wrap the entire SQLite import inside a single Diesel transaction (`conn.transaction::<_, anyhow::Error, _>(...)`) so any failure rolls back completely.
- **`SQLite -> Odoo`:** Odoo JSON-RPC lacks multi-request transactions; mitigate via upfront validation, `--dry-run`, name-based project/task reuse on re-runs, and structured `MigrationReport` output.
- Zero panics across all migration code (`anyhow::Result` everywhere, propagating DB/RPC/parsing errors with context).

### 6. Files to Create / Modify
- **New migration:**
  - `migrations/sqlite/<timestamp>_fix_project_task_dependencies_check/{up.sql,down.sql}`
  - `migrations/postgres/<timestamp>_fix_project_task_dependencies_check/{up.sql,down.sql}`
- **`app_core`:**
  - `src/app_core/src/lib.rs` — export `pub mod migration;`
  - `src/app_core/src/migration.rs` — DTOs, `MigrationSource`, `MigrationTarget`, `MigrationOptions`, `MigrationReport`, validation, and `migrate()`
  - `src/app_core/src/data_managing.rs` — dual-backend `StorageConfig` (`SqliteConfig`, `OdooConfig`, `StorageBackendKind`, optional `active`)
  - `src/app_core/src/data_managing/data_sqlite.rs` — implement `MigrationSource` & `MigrationTarget`
  - `src/app_core/src/data_managing/data_sqlite/queries/{project.rs,task.rs,time_entries.rs}` — bulk read & transactional import helpers
  - `src/app_core/src/data_managing/data_odoo.rs` — implement `MigrationSource` & `MigrationTarget` (`search_read`, two-pass `parent_id` writes, `account.analytic.line` creation with explicit `date` and `unit_amount`)
- **`cli`:**
  - `src/cli/src/main.rs` — add `Commands::Migrate { from, to, dry_run, skip_active, include_archived, no_dedup_entries }` and route to `subcommands::migrate`
  - `src/cli/src/subcommands.rs` — export `pub mod migrate;`
  - `src/cli/src/subcommands/migrate.rs` — build source & target storages, execute `migration::migrate`, and format/print the report & warnings
- **Docs / Config example:**
  - `docs/readme.md` — document dual-backend `config.toml` and `migrate` CLI usage

### 7. Verification & Testing Plan
All tests run via `cargo test` in `src/` without requiring a live Odoo server:
1. **SQLite schema fix test:** verify in-memory SQLite allows inserting `(project_id = 1, task_id = 1)` into `project_task_dependencies` after the new migration.
2. **Dual-backend config parsing tests:**
   - Single `[storage.sqlite]` (no `active`) still works.
   - Single `[storage.odoo]` (no `active`) still works.
   - Both `[storage.sqlite]` and `[storage.odoo]` with `active = "odoo"` resolves active storage for `record`/`link` and both backends for `migrate`.
   - Both configured without `active` returns a clear error for `record`/`link`, while still working for `migrate`.
3. **`SQLite -> Odoo` integration test (in-memory SQLite + mock HTTP Odoo JSON-RPC server):**
   - Verifies created projects, tasks, two-pass `parent_id` writes, and `account.analytic.line` payloads (`date`, `unit_amount` in decimal hours, `name`).
   - Verifies multi-parent task warning and active timer rejection / `--skip-active`.
4. **`Odoo -> SQLite` integration test (mock HTTP Odoo server + in-memory SQLite):**
   - Verifies closed tasks (`is_closed = true`) are exported by default.
   - Verifies `account.analytic.line` entries land in SQLite's `time_entries` table with expected `duration` (seconds), synthesized `start_time`/`end_time` (non-null, so `get_timer_state()` returns `NotStarted`), and `description`.
   - Verifies taskless Odoo entry behavior (per Q1 decision) and rollback on transactional error.
5. **Idempotency & `--dry-run` tests:**
   - Re-running migration reuses existing projects/tasks, skips duplicate links/entries, and reports accurate `created`/`reused`/`skipped` counts.
   - `--dry-run` performs zero writes on the target backend.
