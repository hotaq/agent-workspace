// No console window next to the app on Windows release builds
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// One place for the app config: generate_context! may only appear once per crate on macOS
fn context() -> tauri::Context {
    tauri::generate_context!()
}

fn main() {
    tauri::Builder::default()
        .run(context())
        .expect("error while running agent-workspace");
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_window_titled_agent_workspace() {
        let context = super::context();
        let titles: Vec<_> = context.config().app.windows.iter().map(|w| w.title.as_str()).collect();
        assert_eq!(titles, ["agent-workspace"]);
    }
}
