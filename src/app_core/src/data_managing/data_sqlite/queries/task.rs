use crate::data_managing::data_sqlite::models::{NewTask, NewTaskTaskDependency};
use crate::data_managing::data_sqlite::schema::{
    project_task_dependencies, task_task_dependencies, tasks,
    tasks::dsl::tasks as other_task,
};
use diesel::prelude::*;

pub fn create_task(
    conn: &mut SqliteConnection,
    task_title: &str,
    task_description: Option<&str>,
    task_status_id: Option<i32>,
    task_position: Option<i32>,
    task_finish_at_initial: Option<&str>,
    task_finish_at: Option<&str>,
    task_created_at: &str,
    task_updated_at: &str,
    task_time_spent: Option<i32>,
) -> i32 {
    diesel::insert_into(other_task)
        .values(&NewTask {
            title: task_title,
            description: task_description,
            status_id: task_status_id,
            position: task_position,
            finish_at_initial: task_finish_at_initial,
            finish_at: task_finish_at,
            created_at: task_created_at,
            updated_at: task_updated_at,
            time_spent: task_time_spent,
        })
        .returning(tasks::id)
        .get_result::<i32>(conn)
        .expect("Error storing new task")
}

pub fn get_tasks_from_project(
    conn: &mut SqliteConnection,
    parent_project_id: i32,
) -> Vec<(String, i32)> {
    match tasks::dsl::tasks
        .inner_join(project_task_dependencies::dsl::project_task_dependencies)
        .filter(project_task_dependencies::dsl::project_id.eq(parent_project_id))
        .select((tasks::dsl::title, tasks::dsl::id))
        .load::<(String, i32)>(conn)
    {
        Ok(task_list) => task_list,
        Err(err_msg) => panic!(
            "Error searching all tasks from project id: {} \n {}",
            parent_project_id, err_msg
        ),
    }
}

pub fn link_task_2_task(conn: &mut SqliteConnection, task_parent_id: i32, task_child_id: i32) {
    let new_dependency = NewTaskTaskDependency {
        parent_id: task_parent_id,
        child_id: task_child_id,
    };

    diesel::insert_into(task_task_dependencies::table)
        .values(&new_dependency)
        .execute(conn)
        .expect("Error linking task to task");
}
