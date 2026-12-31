pub mod bots;
pub mod chat;
pub mod codex;
pub mod engine;
pub mod links;
pub mod memory;
pub mod notes;
pub mod runtime;
pub mod settings;
pub mod store;
pub mod vault;
pub mod workspace;
#[cfg(test)]
mod testkit;

use tauri::{Manager, Runtime};

// One place for the app config: generate_context! may only appear once per crate on macOS
fn context<R: Runtime>() -> tauri::Context<R> {
    tauri::generate_context!()
}

/// The app's own page: `tauri://localhost` (macOS, Linux) or `http(s)://tauri.localhost` (Windows).
/// The webview may only ever show this page (S6): a link from an answer, by any click or menu, never navigates it away.
pub fn app_page(url: &tauri::Url) -> bool {
    let host = url.host_str();
    if url.port().is_some() {
        return false; // Tauri serves the page on the default port only (Security: no other port on tauri.localhost)
    }
    match url.scheme() {
        "tauri" => host == Some("localhost"),
        "http" | "https" => host == Some("tauri.localhost"),
        _ => false,
    }
}

/// Keeps the webview on the app's page. New windows are refused already: no new-window handler is set.
fn stay_on_app_page<R: Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("stay-on-app-page").on_navigation(|_, url| app_page(url)).build()
}

fn with_commands<R: Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder
        // S34: the Links run and its result, in memory only
        .manage(std::sync::Arc::new(links::session::Links::default()))
        // Links in answers open in the browser only when the screen asks (S6); scope: capabilities/main.json.
        // The plugin's own click script is off: it would open any link, not only the ones the screen checked.
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .plugin(stay_on_app_page())
        // A new page (a reload, or the page's process died) holds no chat's turns: chats read them from disk again
        .on_page_load(|webview, payload| {
            if matches!(payload.event(), tauri::webview::PageLoadEvent::Started) {
                if let Some(chats) = webview.try_state::<std::sync::Arc<chat::Chats>>() {
                    chats.page_loaded();
                }
                // S34: the new page shows no Undo
                if let Some(links) = webview.try_state::<std::sync::Arc<links::session::Links>>() {
                    links.leave();
                }
            }
        })
        // S34: a window that is gone can show no Links run
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed)
                && let Some(chats) = window.try_state::<std::sync::Arc<chat::Chats>>()
            {
                chats.links_cancel();
            }
        })
        // S10 "Choose folder…": the folder dialog is opened by `chat_choose_folder` in Rust only. capabilities/main.json
        // grants the webview no dialog permission, so the plugin's own commands stay refused.
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            chat::chat_new,
            chat::chat_check_account,
            chat::claude_status,
            chat::claude_download,
            chat::claude_sign_in,
            chat::claude_cancel_sign_in,
            chat::chat_list,
            chat::chat_rename,
            chat::chat_archive,
            chat::chat_unarchive,
            chat::chat_delete,
            chat::chat_open,
            chat::chat_engine_switch,
            chat::chat_engine_options,
            chat::chat_handoff,
            chat::chat_send,
            chat::chat_compact,
            chat::chat_steer,
            chat::chat_capabilities,
            chat::chat_stop,
            chat::chat_release,
            chat::chat_close,
            chat::chat_folders,
            chat::chat_approve,
            chat::chat_mcp_servers,
            chat::models_list,
            chat::claude_models_list,
            chat::chat_model,
            chat::chat_model_set,
            chat::chat_choose_folder,
            chat::bot_list,
            chat::default_folder,
            chat::bot_chats,
            chat::bot_create,
            chat::bot_save,
            chat::bot_delete,
            chat::bot_pin,
            chat::bot_folder,
            chat::bot_seen,
            memory::memory_list,
            memory::memory_folders,
            memory::memory_add,
            memory::memory_edit,
            memory::memory_delete,
            memory::memory_restore,
            memory::memory_preview,
            memory::memory_model_list,
            memory::memory_model_delete,
            memory::memory_model_edit,
            memory::memory_keep_as_mine,
            memory::memory_set_pinned,
            memory::memory_undo,
            chat::memory_suggestion_save,
            chat::memory_suggestion_dismiss,
            chat::rule_list,
            chat::rule_reveal,
            chat::rule_create,
            chat::rule_update,
            chat::rule_delete,
            chat::rule_card_accept,
            chat::rule_card_replace,
            chat::rule_undo,
            notes::note_list,
            notes::note_get,
            notes::note_create,
            notes::note_restore,
            notes::note_update,
            notes::note_delete,
            notes::note_search,
            notes::note_backlinks,
            notes::note_share,
            links::session::links_view,
            links::session::links_run,
            links::session::links_cancel,
            links::session::links_change,
            links::session::links_undo,
            links::session::links_note_start,
            links::session::links_note_view,
            links::session::links_note_apply,
            links::session::links_leave,
            settings::settings_get,
            settings::settings_set,
            engine::claude::admin::mcp_servers_list,
            engine::claude::admin::mcp_server_edit_info,
            engine::claude::admin::mcp_server_save,
            engine::claude::admin::mcp_server_toggle,
            engine::claude::admin::mcp_server_remove,
            engine::claude::admin::mcp_server_undo,
            engine::claude::admin::mcp_server_forget,
            notes::access_get,
            notes::access_set,
            notes::access_preview
        ])
}

/// S35: bot folders are made under this as `Thoth/Bots/<name>`. A debug build takes it from `THOTH_DEV_BOT_ROOT` only,
/// so a test app never touches the real `~/Thoth`; with no value it makes none.
fn bot_home() -> Option<std::path::PathBuf> {
    #[cfg(debug_assertions)]
    return std::env::var_os("THOTH_DEV_BOT_ROOT").map(Into::into);
    #[cfg(not(debug_assertions))]
    workspace::folder::account_home(codex::user_id())
}

/// The app's commands and state on any runtime. `codex` is the Codex executable; the chats folder is
/// `<app data>/codex-chats` (S8). Folder chats (S10) record their chats in the app data folder, which they (and the
/// chats folder) can never use as a work folder; where they are not available (not macOS) only text-only chats run.
pub fn app<R: Runtime>(builder: tauri::Builder<R>, codex: &str) -> tauri::Builder<R> {
    let codex = codex.to_owned();
    with_commands(builder).setup(move |app| {
        let data = app.path().app_data_dir()?;
        let folder = data.join("codex-chats");
        let workspace = workspace::Workspace::new(&codex, &data, &folder).ok();
        // S18 L3: the notes page; always managed, a vault that cannot open answers `notes_unavailable`. The chats read the
        // same vault and the same rules (L2): a chat is told of a note only as far as the page lets its bot see it.
        let notes = std::sync::Arc::new(notes::Notes::in_background(&data));
        let mut chats = chat::Chats::with_workspace(&codex, folder, workspace).with_memory(memory::Memory::at(&data).with_bots(std::sync::Arc::new(bots::Bots::at(&data)))).with_bots(bots::Bots::at(&data).with_home(bot_home())).with_claude_home(memory::claude_home()).with_codex_home(memory::codex_home());
        // S28: model memory is behind one build switch (on since PR 4, which has its UI)
        if let Some(model) = memory::tools::model_store(&data) {
            chats = chats.with_model_memory(model.with_bots(std::sync::Arc::new(bots::Bots::at(&data))));
        }
        // S26: a notes file that a crash left behind is removed now (no Claude process is running yet)
        memory::prompt_file::sweep(&data.join("accounts").join(chat::CLAUDE_ACCOUNT));
        if let Some(source) = notes.source() {
            chats = chats.with_notes(source);
        }
        app.manage(std::sync::Arc::new(chats));
        app.manage(notes);
        let settings = std::sync::Arc::new(settings::Settings::at(&data));
        app.manage(settings.clone());
        // S27: the owner's MCP servers. The confirmation is the Mac's own dialog, opened from Rust only (the webview has no dialog permission)
        let handle = app.handle().clone();
        let confirm: engine::claude::admin::Confirm = std::sync::Arc::new(move |ask| {
            use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
            handle.dialog().message(ask.body.as_str()).title(ask.title.as_str()).kind(MessageDialogKind::Warning).buttons(MessageDialogButtons::OkCancelCustom(ask.ok.into(), "Cancel".into())).blocking_show()
        });
        let admin = std::sync::Arc::new(engine::claude::admin::McpAdmin::new(settings, data.clone(), confirm).with_bot_home(bot_home()));
        app.manage(admin); // its start-up sweep runs in `run` (never in a test's mock app, whose data folder is the real app's)
        Ok(())
    })
}

/// [`app`] with the chats folder given (tests)
pub fn app_in<R: Runtime>(builder: tauri::Builder<R>, codex: &str, folder: std::path::PathBuf) -> tauri::Builder<R> {
    with_commands(builder).manage(std::sync::Arc::new(chat::Chats::new(codex, folder)))
}

/// [`app_in`] with folder chats (tests)
#[cfg(test)]
pub(crate) fn app_with(builder: tauri::Builder<tauri::test::MockRuntime>, chats: chat::Chats) -> tauri::Builder<tauri::test::MockRuntime> {
    with_commands(builder).manage(std::sync::Arc::new(chats))
}

pub fn run() {
    let app = app(tauri::Builder::default(), "codex")
        .build(context())
        .expect("error while building agent-workspace");
    let mut prewarmed = false;
    app.run(move |app, event| match event {
        tauri::RunEvent::Ready if !prewarmed => {
            prewarmed = true;
            if let Some(chats) = app.try_state::<std::sync::Arc<chat::Chats>>() {
                chats.prewarm();
            }
            // S27: a secret file of a server that is not in the list any more (a quit while Undo was open) is removed
            if let Some(admin) = app.try_state::<std::sync::Arc<engine::claude::admin::McpAdmin>>() {
                admin.sweep();
            }
        }
        tauri::RunEvent::Exit => {
            if let Some(chats) = app.try_state::<std::sync::Arc<chat::Chats>>() {
                chats.close(); // never leave Codex running after the app
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use tauri::test::{get_ipc_response, mock_builder, INVOKE_KEY};
    use tauri::webview::InvokeRequest;

    #[test]
    fn one_window_titled_thoth() {
        let context = super::context::<tauri::Wry>();
        let titles: Vec<_> = context.config().app.windows.iter().map(|w| w.title.as_str()).collect();
        assert_eq!(titles, ["Thoth"]);
    }

    #[test]
    fn the_webview_stays_on_the_app_page() {
        let ok = |u: &str| super::app_page(&u.parse().unwrap());
        for page in ["tauri://localhost", "tauri://localhost/index.html", "http://tauri.localhost/", "https://tauri.localhost/x"] {
            assert!(ok(page), "{page}");
        }
        for away in [
            "https://example.com/",
            "http://localhost:1420/",
            "tauri://evil",
            "https://tauri.localhost.evil.com/",
            "http://tauri.localhost:8080/",
            "https://tauri.localhost:1/",
            "tauri://localhost:1420/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,x",
            "about:blank",
            "mailto:a@b.c",
        ] {
            assert!(!ok(away), "{away}");
        }
    }

    /// The opener's scope in capabilities/main.json, checked by Tauri itself (the real app config, mock runtime):
    /// only http, https and mailto URLs may be opened. Allowed URLs are not tried here: that would open a browser.
    #[test]
    fn the_opener_refuses_other_schemes_at_the_tauri_layer() {
        let app = super::app(mock_builder(), "codex").build(super::context()).unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,<script>alert(1)</script>",
            "tel:+6612345678",
            "ftp://example.com/x",
            "example.com",
            "/relative/path",
            "vscode://file/etc/passwd",
        ] {
            let res = get_ipc_response(
                &webview,
                InvokeRequest {
                    cmd: "plugin:opener|open_url".into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: "tauri://localhost".parse().unwrap(),
                    body: tauri::ipc::InvokeBody::Json(serde_json::json!({ "url": url })),
                    headers: Default::default(),
                    invoke_key: INVOKE_KEY.to_string(),
                },
            );
            let err = res.expect_err(url);
            assert_eq!(err, serde_json::json!(format!("Not allowed to open url {url}")), "{url}");
        }
        // open_path and reveal_item_in_dir are not granted at all
        for (cmd, body) in [
            ("plugin:opener|open_path", serde_json::json!({ "path": "/etc" })),
            ("plugin:opener|reveal_item_in_dir", serde_json::json!({ "paths": ["/etc"] })),
        ] {
            let res = get_ipc_response(
                &webview,
                InvokeRequest {
                    cmd: cmd.into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: "tauri://localhost".parse().unwrap(),
                    body: tauri::ipc::InvokeBody::Json(body),
                    headers: Default::default(),
                    invoke_key: INVOKE_KEY.to_string(),
                },
            );
            let err = format!("{:?}", res.expect_err(cmd));
            assert!(err.contains("not allowed"), "{cmd}: {err}");
        }
    }

    /// S10: the dialog plugin is there for `chat_choose_folder` (Rust) only; the webview may call none of its commands
    #[test]
    fn the_webview_may_not_open_dialogs_itself() {
        let app = super::app(mock_builder(), "codex").build(super::context()).unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        // and tauri-plugin-fs (a library of the dialog plugin) is not registered: its commands are refused too (Security #76)
        for cmd in ["plugin:dialog|open", "plugin:dialog|save", "plugin:dialog|message", "plugin:dialog|ask", "plugin:dialog|confirm", "plugin:fs|read_file", "plugin:fs|read_dir", "plugin:fs|write_file"] {
            let res = get_ipc_response(
                &webview,
                InvokeRequest {
                    cmd: cmd.into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: "tauri://localhost".parse().unwrap(),
                    body: tauri::ipc::InvokeBody::Json(serde_json::json!({ "options": { "directory": true }, "message": "x", "path": "/etc/hosts" })),
                    headers: Default::default(),
                    invoke_key: INVOKE_KEY.to_string(),
                },
            );
            let err = format!("{:?}", res.expect_err(cmd));
            assert!(err.contains("not allowed") || err.contains("not found"), "{cmd}: {err}");
        }
    }

    /// The overlay title bar (S9): the screen may move the window from its top row and zoom it on a double click,
    /// checked by Tauri itself on the real capability file; every other window command stays refused
    #[test]
    fn the_window_may_only_be_dragged_and_zoomed_from_the_screen() {
        let app = super::app(mock_builder(), "codex").build(super::context()).unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        let call = |cmd: &str| {
            get_ipc_response(
                &webview,
                InvokeRequest {
                    cmd: format!("plugin:window|{cmd}"),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: "tauri://localhost".parse().unwrap(),
                    body: tauri::ipc::InvokeBody::Json(serde_json::json!({ "label": "main", "value": "x", "title": "x", "size": { "Logical": { "width": 1.0, "height": 1.0 } } })),
                    headers: Default::default(),
                    invoke_key: INVOKE_KEY.to_string(),
                },
            )
        };
        for cmd in ["start_dragging", "internal_toggle_maximize"] {
            if let Err(e) = call(cmd) {
                assert!(!format!("{e:?}").contains("not allowed"), "{cmd}: {e:?}");
            }
        }
        for cmd in ["close", "destroy", "set_title", "set_size", "set_position", "minimize", "maximize", "hide", "set_fullscreen", "set_always_on_top", "set_decorations", "set_title_bar_style", "set_content_protected", "set_ignore_cursor_events", "start_resize_dragging", "create"] {
            let err = format!("{:?}", call(cmd).expect_err(cmd));
            assert!(err.contains("not allowed"), "{cmd}: {err}");
        }
    }
}
