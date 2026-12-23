use chrono::Local;
use diesel::prelude::*;
use anyhow::Result;
use std::sync::{Mutex, MutexGuard};

mod db;
mod models;
mod queries;
mod schema;

use super::{Storage, TimerState};

pub struct SqliteStorage {
    connection: Mutex<SqliteConnection>,
}

impl SqliteStorage {
    pub fn new(db_path: &str) -> Self {
        Self {
            connection: Mutex::new(db::establish_connection(db_path)),
        }
    }

    fn lock_db_mutex(&self) -> MutexGuard<'_, SqliteConnection> {
        return self
            .connection
            .lock()
            .expect("Failed to acquire database lock");
    }
}

fn to_sqlite_id(id: i64, label: &str) -> i32 {
    i32::try_from(id).unwrap_or_else(|_| panic!("{} id {} out of i32 range", label, id))
}

impl Storage for SqliteStorage {
    fn get_timer_state(&self) -> (TimerState, Option<i32>) {
        match queries::time_entries::find_incomplete(&mut self.lock_db_mutex()) {
            Some(entry) => (TimerState::Started, Some(entry.id)),
            None => (TimerState::NotStarted, None),
        }
    }

    fn get_projects(&self) -> Vec<(String, i64)> {
        queries::project::get_all_projects(&mut self.lock_db_mutex())
            .into_iter()
            .map(|(name, id)| (name, i64::from(id)))
            .collect()
    }

    fn create_project(&self, project_name: &str) -> i64 {
        let project_id = queries::project::create_project(
            &mut self.lock_db_mutex(),
            project_name,
            None,
            None,
            None,
            "Placeholder",
            "Placeholder",
            None,
        );
        i64::from(project_id)
    }

    fn get_tasks_from_project(&self, project_id: i64) -> Vec<(String, i64)> {
        let project_id = to_sqlite_id(project_id, "project");
        queries::task::get_tasks_from_project(&mut self.lock_db_mutex(), project_id)
            .into_iter()
            .map(|(title, id)| (title, i64::from(id)))
            .collect()
    }

    fn create_task(&self, project_id: i64, task_name: &str) -> i64 {
        let project_id = to_sqlite_id(project_id, "project");
        let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let mut conn = self.lock_db_mutex();
        let task_id = queries::task::create_task(
            &mut conn,
            task_name,
            None,
            None,
            None,
            None,
            None,
            &now,
            &now,
            Some(0),
        );
        queries::project::link_task_to_project(&mut conn, project_id, task_id);
        i64::from(task_id)
    }

    fn start_timer_on_task(
        &self,
        _project_id: i64,
        task_id: i64,
        _project_name: &str,
        _task_name: &str,
    ) -> Result<()> {
        let task_id = to_sqlite_id(task_id, "task");
        // This constant is used for the mutex to be closed as less time as possible
        let start_time_formatted = &Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        queries::time_entries::create_time_entry(
            &mut self.lock_db_mutex(),
            task_id,
            &start_time_formatted,
        )?;
        Ok(())
    }

    fn end_timer_on_task(
        &self,
        entry_to_close_id: &i32,
        description_input: &str,
    ) -> Result<()> {
        // This constant is used for the mutex to be closed as less time as possible
        let end_time_formatted = &Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        queries::time_entries::close_time_entry(
            &mut self.lock_db_mutex(),
            entry_to_close_id,
            end_time_formatted,
            description_input,
        )?;
        Ok(())
    }

    fn link_task_2_task(&self, _project_id: i64, task_parent_id: i64, task_child_id: i64) {
        let task_parent_id = to_sqlite_id(task_parent_id, "parent task");
        let task_child_id = to_sqlite_id(task_child_id, "child task");
        queries::task::link_task_2_task(&mut self.lock_db_mutex(), task_parent_id, task_child_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use diesel::connection::SimpleConnection;

    fn setup_in_memory_sqlite() -> SqliteStorage {
        let storage = SqliteStorage::new(":memory:");
        {
            let mut conn = storage.lock_db_mutex();
            conn.batch_execute(concat!(
                include_str!("../../../../migrations/sqlite/2026-07-16-062517-0000_create_task_statuses/up.sql"),
                "\n",
                include_str!("../../../../migrations/sqlite/2026-07-20-061100-0000_create_tasks/up.sql"),
                "\n",
                include_str!("../../../../migrations/sqlite/2026-07-20-062058-0000_create_task_task_dependencies/up.sql"),
                "\n",
                include_str!("../../../../migrations/sqlite/2026-07-20-062140-0000_project_statuses/up.sql"),
                "\n",
                include_str!("../../../../migrations/sqlite/2026-07-20-062156-0000_projects/up.sql"),
                "\n",
                include_str!("../../../../migrations/sqlite/2026-07-20-062223-0000_project_task_dependencies/up.sql"),
                "\n",
                include_str!("../../../../migrations/sqlite/2026-07-20-182423-0000_time_entry/up.sql"),
                "\n",
                include_str!("../../../../migrations/sqlite/2026-08-03-195122-0000_add_duration_to_time_entry/up.sql"),
            ))
            .unwrap();
        }
        storage
    }

    #[test]
    fn sqlite_storage_creates_and_uses_ids_for_tasks_timers_and_links() {
        let storage = setup_in_memory_sqlite();
        assert_eq!(storage.get_timer_state(), (TimerState::NotStarted, None));

        let alpha_id = storage.create_project("Alpha");
        let beta_id = storage.create_project("Beta");
        assert_eq!(
            storage.get_projects(),
            vec![("Alpha".to_string(), alpha_id), ("Beta".to_string(), beta_id)]
        );

        let setup_id = storage.create_task(beta_id, "Setup");
        let alpha_shared_id = storage.create_task(alpha_id, "Shared");
        let beta_shared_id = storage.create_task(beta_id, "Shared");

        assert_eq!(
            storage.get_tasks_from_project(alpha_id),
            vec![("Shared".to_string(), alpha_shared_id)]
        );
        assert_eq!(
            storage.get_tasks_from_project(beta_id),
            vec![
                ("Setup".to_string(), setup_id),
                ("Shared".to_string(), beta_shared_id)
            ]
        );

        storage.link_task_2_task(beta_id, setup_id, beta_shared_id);

        storage
            .start_timer_on_task(beta_id, beta_shared_id, "Beta", "Shared")
            .unwrap();
        let (state, entry_id) = storage.get_timer_state();
        assert_eq!(state, TimerState::Started);
        let entry_id = entry_id.expect("started timer should return an entry id");

        storage.end_timer_on_task(&entry_id, "Worked on Beta").unwrap();
        assert_eq!(storage.get_timer_state(), (TimerState::NotStarted, None));

        let linked_task_id: i32 = schema::time_entries::table
            .find(entry_id)
            .select(schema::time_entries::task_id)
            .first(&mut *storage.lock_db_mutex())
            .unwrap();
        assert_eq!(i64::from(linked_task_id), beta_shared_id);
    }
}
