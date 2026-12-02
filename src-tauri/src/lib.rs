pub mod chat;
pub mod codex;
#[cfg(test)]
mod testkit;

use tauri::{Manager, Runtime};

// One place for the app config: generate_context! may only appear once per crate on macOS
fn context() -> tauri::Context {
    tauri::generate_context!()
}

/// The app's commands and state on any runtime (the tests use Tauri's mock runtime).
/// `codex` is the Codex executable.
pub fn app<R: Runtime>(builder: tauri::Builder<R>, codex: &str) -> tauri::Builder<R> {
    builder.manage(chat::Chat::new(codex)).invoke_handler(tauri::generate_handler![
        chat::chat_start,
        chat::chat_send,
        chat::chat_stop,
        chat::chat_close
    ])
}

pub fn run() {
    app(tauri::Builder::default(), "codex")
        .build(context())
        .expect("error while building agent-workspace")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<chat::Chat>().close(); // never leave Codex running after the app
            }
        });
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
