use anyhow::{Context, Error, anyhow};
use chrono::{Local, NaiveDateTime};
use odoo_api::{
    OdooClient,
    client::{Authed, ReqwestBlocking},
    jmap, jvec,
    service::orm::{CreateResponseItem, CreateVals},
};
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::{cell::RefCell, fs};

use super::{Storage, TimerState};

const TIMER_STATE_FILE: &str = "cualquier_nombre.txt";

pub struct OdooStorage {
    odoo_client: RefCell<OdooClient<Authed, ReqwestBlocking>>,
    state_file: PathBuf,
}

impl OdooStorage {
    pub fn new(url: &str, db: &str, username: &str, token: &str) -> Self {
        let client = match OdooClient::new_reqwest_blocking(url) {
            Ok(res) => res,
            Err(err) => {
                panic!("An error ocurred when sending request to odoo: {}", err);
            }
        };

        let authenticated_client = match client.authenticate(db, username, token) {
            Ok(res) => res,
            Err(error) => {
                panic!("An error ocurred when authenticating to odoo: {}", error);
            }
        };

        Self {
            odoo_client: RefCell::new(authenticated_client),
            state_file: PathBuf::from(TIMER_STATE_FILE),
        }
    }

    /// Sends an Odoo `create` request, returning the created record ID, and panics with API error details on failure.
    fn create_record(&self, model: &str, values: impl Into<CreateVals>, record_label: &str) -> i64 {
        match self.odoo_client.borrow_mut().create(model, values).send() {
            Ok(data) => extract_created_id(&data.ids, record_label),
            Err(e) => {
                eprintln!("Odoo API Error: {:#?}", e);
                panic!("Error when creating {}", record_label);
            }
        }
    }

    /// Sends an Odoo `write` request for a single record ID and panics with API error details on failure.
    fn modify_record(
        &self,
        model: &str,
        record_id: i32,
        values: Map<String, Value>,
        record_label: &str,
    ) {
        match self
            .odoo_client
            .borrow_mut()
            .write(model, record_id, values)
            .send()
        {
            Ok(resp) if resp.ok => (),
            Ok(_) => panic!(
                "Odoo write returned false when updating {} {}",
                record_label, record_id
            ),
            Err(e) => {
                eprintln!("Odoo API Error: {:#?}", e);
                panic!("Error when updating {}", record_label);
            }
        }
    }
}

#[derive(Debug, PartialEq)]
struct TimerFileState {
    start_time: NaiveDateTime,
    project_id: i64,
    time_entry_id: i32,
}

/// Extracts the created Odoo record ID from a `create` response payload.
fn extract_created_id(ids: &CreateResponseItem, record_label: &str) -> i64 {
    match ids {
        CreateResponseItem::One(id) => i64::from(*id),
        CreateResponseItem::Multi(ids) => i64::from(
            *ids.first()
                .unwrap_or_else(|| panic!("No ID returned when creating {}", record_label)),
        ),
    }
}

/// Extracts `(display_name, id)` pairs from a `search_read` payload.
fn collect_named_ids(data: &Value) -> Vec<(String, i64)> {
    let mut named_ids = Vec::new();
    if let Some(data_array) = data.as_array() {
        for item in data_array {
            if let (Some(name), Some(id)) = (
                item.get("display_name").and_then(|val| val.as_str()),
                item.get("id").and_then(|val| val.as_i64()),
            ) {
                named_ids.push((name.to_string(), id));
            }
        }
    }
    named_ids
}

/// Serializes active timer metadata so `get_timer_state` and `end_timer_on_task` can resume and update the Odoo entry.
fn format_timer_state(
    project_name: &str,
    task_name: &str,
    start_time: &str,
    project_id: i64,
    time_entry_id: i32,
) -> String {
    format!(
        "{}\n{}\n{}\n{}\n{}",
        project_name, task_name, start_time, project_id, time_entry_id
    )
}

/// Parses the local timer state file containing project name, task name, start timestamp, project ID, and time entry ID.
fn parse_timer_state(file_content: &str) -> Result<TimerFileState, Error> {
    let lineas: Vec<&str> = file_content.lines().collect();
    if lineas.len() < 5 {
        return Err(anyhow!(
            "Timer state file is missing required fields (expected 5 lines, got {})",
            lineas.len()
        ));
    }

    let start_time = NaiveDateTime::parse_from_str(lineas[2], "%Y-%m-%d %H:%M:%S")
        .context("Failed to parse the start date string")?;
    let project_id = lineas[3]
        .trim()
        .parse::<i64>()
        .context("Failed to parse project id from state file")?;
    let time_entry_id = lineas[4]
        .trim()
        .parse::<i32>()
        .context("Failed to parse time entry id from state file")?;

    Ok(TimerFileState {
        start_time,
        project_id,
        time_entry_id,
    })
}

impl Storage for OdooStorage {
    // TODO: guardar en una posición absoluta como un .time-logger/data
    fn get_timer_state(&self) -> (TimerState, Option<i32>) {
        if self.state_file.exists() {
            let file_content =
                fs::read_to_string(&self.state_file).expect("Failed to read timer state file");
            let state =
                parse_timer_state(&file_content).expect("Failed to parse timer state file");
            (TimerState::Started, Some(state.time_entry_id))
        } else {
            (TimerState::NotStarted, None)
        }
    }

    fn get_projects(&self) -> Vec<(String, i64)> {
        // Search projects in odoo
        let projects = self
            .odoo_client
            .borrow_mut()
            .execute_kw(
                "project.project",
                "search_read",
                jvec![[["active", "=", true]]],
                jmap! { "fields": ["id", "display_name"] },
            )
            .send()
            .expect("Failed to execute Odoo kw request");

        collect_named_ids(&projects.data)
    }

    fn create_project(&self, project_name: &str) -> i64 {
        self.create_record(
            "project.project",
            jvec![{
                "name": project_name,
            }],
            "project",
        )
    }

    fn get_tasks_from_project(&self, project_id: i64) -> Vec<(String, i64)> {
        // Search tasks in odoo
        let tasks = self
            .odoo_client
            .borrow_mut()
            .execute_kw(
                "project.task",
                "search_read",
                jvec![[
                    ["active", "=", true],
                    ["project_id", "=", project_id],
                    ["is_closed", "=", false]
                ]],
                jmap! { "fields": ["id", "display_name"] },
            )
            .send()
            .expect("Failed to execute Odoo kw request");

        collect_named_ids(&tasks.data)
    }

    fn create_task(&self, project_id: i64, task_name: &str) -> i64 {
        self.create_record(
            "project.task",
            jvec![{
                "name": task_name,
                "project_id": project_id,
            }],
            "task",
        )
    }

    fn start_timer_on_task(
        &self,
        project_id: i64,
        task_id: i64,
        project_name: &str,
        task_name: &str,
    ) -> Result<(), Error> {
        let start_time = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();

        let time_entry_id = self.create_record(
            "account.analytic.line",
            jvec![{
                "name": "/",
                "project_id": project_id,
                "task_id": task_id,
                "unit_amount": 0.0,
            }],
            "time entry",
        );
        let time_entry_id =
            i32::try_from(time_entry_id).context("Time entry ID out of i32 range")?;

        let contenido = format_timer_state(
            project_name,
            task_name,
            &start_time,
            project_id,
            time_entry_id,
        );
        // TODO: No usar este magic name
        fs::write(&self.state_file, contenido)?;
        Ok(())
    }

    fn end_timer_on_task(
        &self,
        entry_to_close_id: &i32,
        description_input: &str,
    ) -> Result<(), Error> {
        if !self.state_file.exists() {
            return Err(anyhow!(
                "Timer state file '{}' does not exist",
                self.state_file.display()
            ));
        }

        let file_content = fs::read_to_string(&self.state_file)?;
        let state = parse_timer_state(&file_content)?;
        if state.time_entry_id != *entry_to_close_id {
            return Err(anyhow!(
                "Timer state file entry id {} does not match requested entry id {}",
                state.time_entry_id,
                entry_to_close_id
            ));
        }

        let current_time = Local::now().naive_local();
        let duration = current_time
            .signed_duration_since(state.start_time)
            .num_minutes() as f64
            / 60.0;

        self.modify_record(
            "account.analytic.line",
            *entry_to_close_id,
            jmap! {
                "name": description_input,
                "unit_amount": duration
            },
            "time entry",
        );

        fs::remove_file(&self.state_file)?;

        Ok(())
    }

    fn link_task_2_task(&self, _project_id: i64, task_parent_id: i64, task_child_id: i64) {
        if task_parent_id == task_child_id {
            panic!(
                "A task cannot be linked as its own parent (task id {})",
                task_child_id
            );
        }

        let task_child_id = i32::try_from(task_child_id)
            .unwrap_or_else(|_| panic!("Child task ID {} out of i32 range", task_child_id));

        self.modify_record(
            "project.task",
            task_child_id,
            jmap! {
                "parent_id": task_parent_id
            },
            "task",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_state_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "time_logger_odoo_test_{}_{}_{}.txt",
            name,
            std::process::id(),
            nanos
        ))
    }

    fn test_storage(state_file: PathBuf) -> OdooStorage {
        let client = OdooClient::new_reqwest_blocking("http://127.0.0.1")
            .unwrap()
            .authenticate_manual("db", "user", 1, "pw", None);
        OdooStorage {
            odoo_client: RefCell::new(client),
            state_file,
        }
    }

    fn read_http_json_body(stream: &mut std::net::TcpStream) -> Value {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 1024];
        loop {
            let n = stream.read(&mut tmp).unwrap();
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(header_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&buf[..header_end]);
                let content_len = headers
                    .lines()
                    .find_map(|line| {
                        let (k, v) = line.split_once(':')?;
                        if k.eq_ignore_ascii_case("content-length") {
                            v.trim().parse::<usize>().ok()
                        } else {
                            None
                        }
                    })
                    .unwrap_or(0);
                let body_start = header_end + 4;
                if buf.len() >= body_start + content_len {
                    return serde_json::from_slice(&buf[body_start..body_start + content_len])
                        .unwrap();
                }
            }
        }
        panic!("Incomplete HTTP request received by mock Odoo server");
    }

    fn send_http_json_response(stream: &mut std::net::TcpStream, body: &Value) {
        let payload = serde_json::to_string(body).unwrap();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        );
        stream.write_all(response.as_bytes()).unwrap();
        stream.flush().unwrap();
    }

    #[test]
    fn odoo_sqlite_pattern_creates_then_updates_time_entry_without_project_or_task_lookup() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let mut recorded_calls: Vec<(String, String, Value)> = Vec::new();
            for _ in 0..5 {
                let (mut stream, _) = listener.accept().unwrap();
                let req = read_http_json_body(&mut stream);
                let req_id = req["id"].clone();
                let args = req["params"]["args"].as_array().unwrap();
                let model = args[3].as_str().unwrap().to_string();
                let method = args[4].as_str().unwrap().to_string();
                let method_args = args[5].clone();

                let result = match (model.as_str(), method.as_str()) {
                    ("project.project", "search_read") => {
                        json!([{"id": 10, "display_name": "Existing"}])
                    }
                    ("project.project", "create") => json!([20]),
                    ("project.task", "create") => json!([30]),
                    ("account.analytic.line", "create") => json!([400]),
                    ("account.analytic.line", "write") => json!(true),
                    other => panic!("Unexpected Odoo RPC call: {:?}", other),
                };

                recorded_calls.push((model, method, method_args));
                send_http_json_response(
                    &mut stream,
                    &json!({"jsonrpc": "2.0", "id": req_id, "result": result}),
                );
            }
            recorded_calls
        });

        let state_path = unique_state_path("e2e");
        let client = OdooClient::new_reqwest_blocking(&format!("http://{}", addr))
            .unwrap()
            .authenticate_manual("db", "user", 1, "pw", None);
        let storage = OdooStorage {
            odoo_client: RefCell::new(client),
            state_file: state_path.clone(),
        };

        assert_eq!(storage.get_timer_state(), (TimerState::NotStarted, None));
        assert_eq!(
            storage.get_projects(),
            vec![("Existing".to_string(), 10)]
        );

        let project_id = storage.create_project("New Project");
        assert_eq!(project_id, 20);
        let task_id = storage.create_task(project_id, "Write tests");
        assert_eq!(task_id, 30);
        storage
            .start_timer_on_task(project_id, task_id, "New Project", "Write tests")
            .unwrap();

        assert_eq!(storage.get_timer_state(), (TimerState::Started, Some(400)));

        storage
            .end_timer_on_task(&400, "Finished feature")
            .unwrap();

        assert_eq!(storage.get_timer_state(), (TimerState::NotStarted, None));
        assert!(!state_path.exists());

        let calls = server.join().unwrap();
        assert_eq!(calls.len(), 5);
        assert_eq!(calls[0].0, "project.project");
        assert_eq!(calls[0].1, "search_read");
        assert_eq!(calls[1].0, "project.project");
        assert_eq!(calls[1].1, "create");
        assert_eq!(calls[2].0, "project.task");
        assert_eq!(calls[2].1, "create");
        assert_eq!(calls[2].2[0][0]["project_id"], json!(20));
        assert_eq!(calls[3].0, "account.analytic.line");
        assert_eq!(calls[3].1, "create");
        assert_eq!(calls[3].2[0][0]["project_id"], json!(20));
        assert_eq!(calls[3].2[0][0]["task_id"], json!(30));
        assert_eq!(calls[3].2[0][0]["unit_amount"], json!(0.0));
        assert_eq!(calls[4].0, "account.analytic.line");
        assert_eq!(calls[4].1, "write");
        assert_eq!(calls[4].2[0], json!([400]));
        assert_eq!(calls[4].2[1]["name"], json!("Finished feature"));
    }

    #[test]
    fn get_tasks_from_project_saves_task_ids_for_start_timer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let mut recorded_calls: Vec<(String, String, Value)> = Vec::new();
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let req = read_http_json_body(&mut stream);
                let req_id = req["id"].clone();
                let args = req["params"]["args"].as_array().unwrap();
                let model = args[3].as_str().unwrap().to_string();
                let method = args[4].as_str().unwrap().to_string();
                let method_args = args[5].clone();

                let result = match (model.as_str(), method.as_str()) {
                    ("project.project", "search_read") => {
                        json!([{"id": 10, "display_name": "Existing"}])
                    }
                    ("project.task", "search_read") => {
                        json!([{"id": 55, "display_name": "Existing Task"}])
                    }
                    ("account.analytic.line", "create") => json!([401]),
                    other => panic!("Unexpected Odoo RPC call: {:?}", other),
                };

                recorded_calls.push((model, method, method_args));
                send_http_json_response(
                    &mut stream,
                    &json!({"jsonrpc": "2.0", "id": req_id, "result": result}),
                );
            }
            recorded_calls
        });

        let state_path = unique_state_path("existing_task");
        let client = OdooClient::new_reqwest_blocking(&format!("http://{}", addr))
            .unwrap()
            .authenticate_manual("db", "user", 1, "pw", None);
        let storage = OdooStorage {
            odoo_client: RefCell::new(client),
            state_file: state_path.clone(),
        };

        let projects = storage.get_projects();
        assert_eq!(projects, vec![("Existing".to_string(), 10)]);
        let tasks = storage.get_tasks_from_project(projects[0].1);
        assert_eq!(tasks, vec![("Existing Task".to_string(), 55)]);
        storage
            .start_timer_on_task(projects[0].1, tasks[0].1, &projects[0].0, &tasks[0].0)
            .unwrap();
        let state = storage.get_timer_state();
        fs::remove_file(&state_path).unwrap();

        assert_eq!(state, (TimerState::Started, Some(401)));

        let calls = server.join().unwrap();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[1].0, "project.task");
        assert_eq!(calls[1].1, "search_read");
        assert_eq!(calls[1].2[0][1], json!(["project_id", "=", 10]));
        assert_eq!(calls[2].0, "account.analytic.line");
        assert_eq!(calls[2].1, "create");
        assert_eq!(calls[2].2[0][0]["project_id"], json!(10));
        assert_eq!(calls[2].2[0][0]["task_id"], json!(55));
    }

    #[test]
    fn link_task_2_task_updates_child_parent_id_in_odoo() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_http_json_body(&mut stream);
            let req_id = req["id"].clone();
            let args = req["params"]["args"].as_array().unwrap();
            let model = args[3].as_str().unwrap().to_string();
            let method = args[4].as_str().unwrap().to_string();
            let method_args = args[5].clone();

            send_http_json_response(
                &mut stream,
                &json!({"jsonrpc": "2.0", "id": req_id, "result": true}),
            );

            (model, method, method_args)
        });

        let client = OdooClient::new_reqwest_blocking(&format!("http://{}", addr))
            .unwrap()
            .authenticate_manual("db", "user", 1, "pw", None);
        let storage = OdooStorage {
            odoo_client: RefCell::new(client),
            state_file: unique_state_path("link_task"),
        };

        storage.link_task_2_task(10, 20, 30);

        let (model, method, method_args) = server.join().unwrap();
        assert_eq!(model, "project.task");
        assert_eq!(method, "write");
        assert_eq!(method_args[0], json!([30]));
        assert_eq!(method_args[1]["parent_id"], json!(20));
    }

    #[test]
    #[should_panic(expected = "A task cannot be linked as its own parent")]
    fn link_task_2_task_panics_on_self_link() {
        let storage = test_storage(unique_state_path("self_link"));
        storage.link_task_2_task(10, 20, 20);
    }

    #[test]
    fn get_timer_state_returns_stored_time_entry_id() {
        let path = unique_state_path("state");
        let content = format_timer_state("Alpha", "Write tests", "2026-12-19 20:30:00", 42, 987);
        fs::write(&path, content).unwrap();

        let storage = test_storage(path.clone());
        let state = storage.get_timer_state();
        fs::remove_file(&path).unwrap();

        assert_eq!(state, (TimerState::Started, Some(987)));
        assert_eq!(storage.get_timer_state(), (TimerState::NotStarted, None));
    }

    #[test]
    fn collect_named_ids_saves_names_and_ids() {
        let data = json!([
            {"id": 10, "display_name": "Alpha"},
            {"id": 25, "display_name": "Beta"},
            {"display_name": "MissingId"}
        ]);

        let named_ids = collect_named_ids(&data);

        assert_eq!(
            named_ids,
            vec![("Alpha".to_string(), 10), ("Beta".to_string(), 25)]
        );
    }

    #[test]
    fn extract_created_id_handles_one_and_multi() {
        assert_eq!(extract_created_id(&CreateResponseItem::One(42), "project"), 42);
        assert_eq!(
            extract_created_id(&CreateResponseItem::Multi(vec![77]), "project"),
            77
        );
    }

    #[test]
    #[should_panic(expected = "No ID returned when creating project")]
    fn extract_created_id_panics_on_empty_multi() {
        extract_created_id(&CreateResponseItem::Multi(vec![]), "project");
    }

    #[test]
    fn parse_timer_state_reads_saved_project_and_entry_ids() {
        let content = format_timer_state("Alpha", "Write tests", "2026-12-19 20:30:00", 42, 321);
        let state = parse_timer_state(&content).expect("valid timer state should parse");

        assert_eq!(
            state.start_time,
            NaiveDateTime::parse_from_str("2026-12-19 20:30:00", "%Y-%m-%d %H:%M:%S").unwrap()
        );
        assert_eq!(state.project_id, 42);
        assert_eq!(state.time_entry_id, 321);
    }

    #[test]
    fn parse_timer_state_errors_when_time_entry_id_is_missing() {
        let content = "Alpha\nWrite tests\n2026-12-19 20:30:00\n42";
        let err = parse_timer_state(content)
            .err()
            .expect("missing time entry id should fail");

        assert!(err.to_string().contains("expected 5 lines, got 4"));
    }

    #[test]
    fn parse_timer_state_errors_when_time_entry_id_is_invalid() {
        let content = "Alpha\nWrite tests\n2026-12-19 20:30:00\n42\nnot-an-id";
        assert!(parse_timer_state(content).is_err());
    }
}
