use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEvent},
    execute,
    style::Print,
    terminal::{Clear, ClearType, disable_raw_mode, enable_raw_mode},
};
use std::io::{self, Write};

use app_core::{data_managing::Storage, utils};

pub fn start_record_note(storage: Box<dyn Storage>) -> Result<(), io::Error> {
    let projects: Vec<(String, i64)> = storage.get_projects();

    // Needed variables
    let mut selected_project: Option<(String, i64)> = None;
    let mut project_tasks: Vec<(String, i64)> = Vec::new();
    let mut selector: Vec<(String, i64)> = Vec::new();
    let mut input_buffer = String::new();
    let mut tab_selector: Option<usize> = None;

    // Activate raw mode
    enable_raw_mode().unwrap();
    print!("> ");
    io::stdout().flush().unwrap();
    execute!(io::stdout(), cursor::SavePosition).unwrap();
    print!("\r\n{:?}", utils::names(&projects));
    execute!(io::stdout(), cursor::RestorePosition).unwrap();
    io::stdout().flush().unwrap();

    loop {
        // Read keyboard event
        if let Ok(Event::Key(KeyEvent { code, .. })) = event::read() {
            match code {
                KeyCode::Char(c) => {
                    tab_selector = None;
                    // Add character to buffer
                    input_buffer.push(c);

                    // Redraw everything
                    let _ = execute!(
                        io::stdout(),
                        cursor::MoveToColumn(0),
                        Clear(ClearType::FromCursorDown),
                        cursor::SavePosition
                    );

                    // Show input line
                    print!("> {}\r\n", input_buffer);

                    // Show buffer below input
                    if selected_project.is_none() {
                        selector = utils::order_vector(&input_buffer, &projects);
                    } else {
                        selector = utils::order_vector(&input_buffer, &project_tasks);
                    }
                    print!("{:?}", utils::names(&selector));

                    // Return to end of input line
                    execute!(
                        io::stdout(),
                        cursor::MoveTo(
                            (2 + input_buffer.len()) as u16,
                            cursor::position().unwrap().1 - 1
                        )
                    )
                    .unwrap();
                    io::stdout().flush().unwrap();
                }
                KeyCode::Enter => {
                    // Clean below cursor
                    execute!(
                        io::stdout(),
                        cursor::MoveTo(0, cursor::position().unwrap().1),
                        Clear(ClearType::FromCursorDown)
                    )
                    .unwrap();

                    // Process complete line
                    print!("\r\n");
                    let user_input = input_buffer.trim().to_string();

                    if let Some((project_name, project_id)) = &selected_project {
                        if tab_selector.is_none() {
                            let task_id = storage.create_task(*project_id, &user_input);
                            match storage.start_timer_on_task(
                                *project_id,
                                task_id,
                                project_name,
                                &user_input,
                            ) {
                                Ok(()) => break,
                                Err(e) => panic!("Failed to start timer on new task: {}", e),
                            }
                        } else {
                            let (task_name, task_id) = &selector[tab_selector.unwrap()];
                            match storage.start_timer_on_task(
                                *project_id,
                                *task_id,
                                project_name,
                                task_name,
                            ) {
                                Ok(()) => break,
                                Err(e) => {
                                    panic!("Failed to start timer on existing task: {}", e)
                                }
                            }
                        }
                    } else if tab_selector.is_none() {
                        let project_id = storage.create_project(&user_input);
                        selected_project = Some((user_input, project_id));
                    } else {
                        let (project_name, project_id) = selector[tab_selector.unwrap()].clone();
                        project_tasks = storage.get_tasks_from_project(project_id);
                        selected_project = Some((project_name, project_id));
                        print!("{:?}", utils::names(&project_tasks));
                    }

                    print!("\r\n");
                    input_buffer.clear();
                    io::stdout().flush().unwrap();
                }
                KeyCode::Backspace => {
                    tab_selector = None;
                    // Delete last character
                    if !input_buffer.is_empty() {
                        input_buffer.pop();

                        //Redraw everthing
                        execute!(
                            io::stdout(),
                            cursor::MoveTo(0, cursor::position().unwrap().1),
                            Clear(ClearType::FromCursorDown)
                        )
                        .unwrap();

                        // Show input line
                        print!("> {}\r\n", input_buffer);

                        // Show projects below
                        if selected_project.is_none() {
                            selector = utils::order_vector(&input_buffer, &projects);
                        } else {
                            selector = utils::order_vector(&input_buffer, &project_tasks);
                        }
                        print!("{:?}", utils::names(&selector));

                        // Return to end of line
                        execute!(
                            io::stdout(),
                            cursor::MoveTo(
                                (2 + input_buffer.len()) as u16,
                                cursor::position().unwrap().1 - 1
                            )
                        )
                        .unwrap();
                        io::stdout().flush().unwrap();
                    }
                }
                KeyCode::Tab => {
                    // Redraw everything
                    let _ = execute!(
                        io::stdout(),
                        cursor::MoveTo(0, cursor::position().unwrap().1),
                        Clear(ClearType::FromCursorDown)
                    );

                    // Show input line
                    print!(">{}\r\n", input_buffer);

                    // Show selector below
                    if selected_project.is_none() {
                        selector = utils::order_vector(&input_buffer, &projects);
                    } else {
                        selector = utils::order_vector(&input_buffer, &project_tasks);
                    }
                    if tab_selector == None {
                        tab_selector = Some(0);
                    } else {
                        if tab_selector.unwrap() >= selector.len() - 1 {
                            tab_selector = Some(0);
                        } else {
                            tab_selector = Some(tab_selector.unwrap() + 1);
                        }
                    }

                    for (i, (item, _)) in selector.iter().enumerate() {
                        if Some(i) == tab_selector {
                            // Highlighted item
                            let _ = execute!(
                                io::stdout(),
                                crossterm::style::SetAttribute(
                                    crossterm::style::Attribute::Reverse
                                ),
                                Print(item),
                                crossterm::style::SetAttribute(
                                    crossterm::style::Attribute::NoReverse
                                )
                            );
                        } else {
                            // Normal item
                            print!("{}", item);
                        }
                        if i != selector.len() - 1 {
                            print!(", ");
                        }
                    }

                    // Come back to end of line
                    execute!(
                        io::stdout(),
                        cursor::MoveTo(
                            (2 + input_buffer.len()) as u16,
                            cursor::position().unwrap().1 - 1
                        )
                    )
                    .unwrap();
                    io::stdout().flush().unwrap();
                }
                KeyCode::BackTab => {
                    // Redraw everything
                    let _ = execute!(
                        io::stdout(),
                        cursor::MoveTo(0, cursor::position().unwrap().1),
                        Clear(ClearType::FromCursorDown)
                    );

                    //Show input line
                    print!(">{}\r\n", input_buffer);

                    // Show selector below
                    if selected_project.is_none() {
                        selector = utils::order_vector(&input_buffer, &projects);
                    } else {
                        selector = utils::order_vector(&input_buffer, &project_tasks);
                    }
                    if tab_selector == None || tab_selector.unwrap() == 0 {
                        tab_selector = Some(selector.len() - 1);
                    } else {
                        tab_selector = Some(tab_selector.unwrap() - 1);
                    }

                    for (i, (item, _)) in selector.iter().enumerate() {
                        if Some(i) == tab_selector {
                            // Highlighted item
                            let _ = execute!(
                                io::stdout(),
                                crossterm::style::SetAttribute(
                                    crossterm::style::Attribute::Reverse
                                ),
                                Print(item),
                                crossterm::style::SetAttribute(
                                    crossterm::style::Attribute::NoReverse
                                ),
                            );
                        } else {
                            // Normal item
                            print!("{}", item);
                        }
                        if i != selector.len() - 1 {
                            print!(", ");
                        }
                    }

                    // Come back to end of line
                    execute!(
                        io::stdout(),
                        cursor::MoveTo(
                            (2 + input_buffer.len()) as u16,
                            cursor::position().unwrap().1 - 1
                        )
                    )
                    .unwrap();
                    io::stdout().flush().unwrap();
                }
                KeyCode::Esc => {
                    let _ = execute!(
                        io::stdout(),
                        cursor::RestorePosition,
                        Clear(ClearType::FromCursorDown),
                    );
                    let _ = io::stdout().flush();
                    println!("> Saliendo del programa...\r");
                    break;
                }
                _ => {}
            }
            let _ = execute!(io::stdout(), cursor::RestorePosition);
            let _ = io::stdout().flush();
        }
    }

    disable_raw_mode().unwrap();
    Ok(())
}

pub fn end_record_note(storage: Box<dyn Storage>, time_entry_id: i32) -> Result<(), io::Error> {
    enable_raw_mode().unwrap();

    let mut input_buffer = String::new();

    print!("> ");
    io::stdout().flush().unwrap();
    loop {
        if let Ok(Event::Key(KeyEvent { code, .. })) = event::read() {
            match code {
                KeyCode::Char(c) => {
                    input_buffer.push(c);

                    // Redraw everything
                    execute!(
                        io::stdout(),
                        cursor::MoveTo(0, cursor::position().unwrap().1),
                        Clear(ClearType::FromCursorDown)
                    )
                    .unwrap();

                    //Show input line
                    print!("> {}\r\n", input_buffer);

                    // Come back to end of line
                    execute!(
                        io::stdout(),
                        cursor::MoveTo(
                            (2 + input_buffer.len()) as u16,
                            cursor::position().unwrap().1 - 1
                        )
                    )
                    .unwrap();
                    io::stdout().flush().unwrap();
                }
                KeyCode::Enter => {
                    // Clean code below cursor
                    execute!(
                        io::stdout(),
                        cursor::MoveTo(0, cursor::position().unwrap().1),
                        Clear(ClearType::FromCursorDown)
                    )
                    .unwrap();

                    // Process line
                    print!("\r\n");

                    match storage.end_timer_on_task(&time_entry_id, &input_buffer) {
                        Ok(()) => break,
                        Err(e) => panic!("Failed to stop time entry: {}", e),
                    }
                }
                KeyCode::Backspace => {
                    // Delete last character
                    if !input_buffer.is_empty() {
                        input_buffer.pop();

                        // Redraw everything
                        execute!(
                            io::stdout(),
                            cursor::MoveTo(0, cursor::position().unwrap().1),
                            Clear(ClearType::FromCursorDown)
                        )
                        .unwrap();

                        //Show input line
                        print!("> {}\r\n", input_buffer);

                        // Come back to end of line
                        execute!(
                            io::stdout(),
                            cursor::MoveTo(
                                (2 + input_buffer.len()) as u16,
                                cursor::position().unwrap().1 - 1
                            )
                        )
                        .unwrap();
                        io::stdout().flush().unwrap();
                    }
                }
                KeyCode::Esc => {
                    print!("\r\n\r\n");
                    println!("Saliendo del programa...\r");
                    break;
                }
                _ => {}
            }
        }
    }

    disable_raw_mode().unwrap();
    Ok(())
}
