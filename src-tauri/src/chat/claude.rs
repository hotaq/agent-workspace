use super::*;
use crate::engine::claude::ClaudeEngine;
use crate::runtime::LoginControl;

const ACCOUNT: &str = "default";
const MODELS: [&str; 3] = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"];

#[derive(Default)]
pub(super) struct Claude {
    engines: Mutex<HashMap<&'static str, Arc<ClaudeEngine>>>,
    setup: Mutex<Setup>,
}

#[derive(Default)]
struct Setup {
    downloading: bool,
    download_failed: bool,
    signing_in: Option<Arc<LoginControl>>,
}

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClaudeStatus {
    NotDownloaded,
    Downloading,
    SignedOut,
    SigningIn,
    Ready,
    Failed,
    Unsupported,
}

pub(super) fn error(kind: &'static str, message: &str) -> ErrorPayload {
    ErrorPayload { kind, message: message.into(), turn: None, chat: None, path: None, why: None }
}

impl Claude {
    pub(super) fn close(&self) {
        if let Some(cancel) = self.setup.lock().unwrap().signing_in.as_ref() {
            cancel.cancel();
        }
        for (_, engine) in self.engines.lock().unwrap().drain() {
            engine.close();
        }
    }
}

impl Chats {
    fn claude_data(&self) -> &Path {
        self.folder.parent().expect("app data directory")
    }

    fn claude_status(&self) -> ClaudeStatus {
        if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            return ClaudeStatus::Unsupported;
        }
        {
            let setup = self.claude.setup.lock().unwrap();
            if setup.downloading { return ClaudeStatus::Downloading; }
            if setup.signing_in.is_some() { return ClaudeStatus::SigningIn; }
            if setup.download_failed { return ClaudeStatus::Failed; }
        }
        match crate::runtime::auth_status(self.claude_data(), ACCOUNT) {
            Ok(status) if status.logged_in => ClaudeStatus::Ready,
            Ok(_) => ClaudeStatus::SignedOut,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => ClaudeStatus::NotDownloaded,
            Err(_) => ClaudeStatus::Failed,
        }
    }

    pub(super) fn new_claude_chat(&self, since: u64, model: Option<&str>) -> Result<NewChat, ErrorPayload> {
        let model = MODELS.into_iter().find(|name| Some(*name) == model)
            .ok_or_else(|| error("bad_model", "Choose a supported Claude model"))?;
        let fail = |e: CodexError| ErrorPayload::from(&e);
        if self.claude_status() != ClaudeStatus::Ready {
            return Err(error("claude_not_ready", "Set up and sign in to Claude first"));
        }
        let engine = {
            let mut engines = self.claude.engines.lock().unwrap();
            if self.epoch() != since { return Err(fail(CodexError::Closed)); }
            engines.entry(model).or_insert_with(|| {
                Arc::new(ClaudeEngine::new(self.claude_data().to_owned(), ACCOUNT.into(), model.into()))
            }).clone()
        };
        let turn = Arc::new(Turns::default());
        let conv = engine.new_chat_in(turn.clone(), DEFAULT_TIMEOUT, "").map_err(|e| match e {
            CodexError::Busy => error("claude_max_chats", "Three Claude sessions are open. Try again after one goes idle."),
            CodexError::Closed => fail(e),
            _ => error("claude_start_failed", "Claude couldn't start"),
        })?;
        let chat = conv.thread_id().to_owned();
        let mut entries = self.chats.lock().unwrap();
        if self.epoch() != since {
            conv.close();
            return Err(fail(CodexError::Closed));
        }
        let mut entry = Entry::new(&chat, Some((conv, since)), turn);
        Arc::get_mut(&mut entry).unwrap().engine = EngineId::Claude;
        entries.insert(chat.clone(), entry);
        Ok(NewChat { chat, folder: None })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn send_claude<R: Runtime>(&self, chat: &str, entry: &Entry, since: u64, turn: u64,
        reserved: Result<TurnGuard, CodexError>, text: &str, app: &AppHandle<R>) -> Result<Answer, ErrorPayload>
    {
        let outcome = reserved.and_then(|guard| {
            if self.epoch() != since { return Err(CodexError::Closed); }
            self.conversation(entry, since)?.run(&guard, text, |p| {
                drop(app.emit(PIECE, PiecePayload { chat: chat.into(), turn, item: p.item.clone(), text: p.text.clone() }));
            })
        }).map(|parts| Answer::new(turn, parts));
        match outcome {
            Ok(a) => {
                drop(app.emit(DONE, DonePayload { chat: chat.into(), turn, text: a.text.clone(), parts: a.parts.clone() }));
                Ok(a)
            }
            Err(e) => {
                let payload = match e {
                    CodexError::Busy => error("busy", "Claude is still answering"),
                    CodexError::NotSent | CodexError::Stopped | CodexError::Closed
                    | CodexError::TextTooLong | CodexError::ContextLost => ErrorPayload::from(&e),
                    _ => error("claude_answer_failed", "Claude couldn't answer. Start a new chat."),
                }.in_turn(turn).in_chat(chat);
                if e != CodexError::Busy { drop(app.emit(ERROR, &payload)); }
                Err(payload)
            }
        }
    }
}

#[tauri::command]
pub async fn claude_status(state: State<'_, Arc<Chats>>) -> Result<ClaudeStatus, ErrorPayload> {
    let chats = chats(&state);
    work(move || Ok(chats.claude_status())).await
}

#[tauri::command]
pub async fn claude_download(state: State<'_, Arc<Chats>>) -> Result<ClaudeStatus, ErrorPayload> {
    let chats = chats(&state);
    work(move || {
        if !cfg!(all(target_os = "macos", target_arch = "aarch64")) { return Ok(ClaudeStatus::Unsupported); }
        {
            let mut setup = chats.claude.setup.lock().unwrap();
            if setup.downloading { return Ok(ClaudeStatus::Downloading); }
            if setup.signing_in.is_some() { return Ok(ClaudeStatus::SigningIn); }
            setup.downloading = true;
        }
        let installed = std::fs::create_dir_all(chats.claude_data())
            .and_then(|()| crate::runtime::install(chats.claude_data())).is_ok();
        {
            let mut setup = chats.claude.setup.lock().unwrap();
            setup.downloading = false;
            setup.download_failed = !installed;
        }
        Ok(chats.claude_status())
    }).await
}

#[tauri::command]
pub async fn claude_sign_in<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>) -> Result<ClaudeStatus, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || {
        let cancel = {
            let mut setup = chats.claude.setup.lock().unwrap();
            if chats.epoch() != since { return Err(ErrorPayload::from(&CodexError::Closed)); }
            if setup.downloading { return Ok(ClaudeStatus::Downloading); }
            if setup.signing_in.is_some() { return Ok(ClaudeStatus::SigningIn); }
            let cancel = Arc::new(LoginControl::default());
            setup.signing_in = Some(cancel.clone());
            cancel
        };
        let result = crate::runtime::login(chats.claude_data(), ACCOUNT, &cancel, |url| {
            use tauri_plugin_opener::OpenerExt;
            app.opener().open_url(url, None::<&str>).map_err(|_| ())
        });
        chats.claude.setup.lock().unwrap().signing_in = None;
        if let Err(reason) = &result {
            if !cancel.cancelled() {
                return Err(match reason {
                    crate::runtime::LoginError::Keychain => error("claude_keychain", "Claude couldn't save your sign-in in Keychain"),
                    _ => error("claude_sign_in_failed", "Claude couldn't sign in"),
                });
            }
        }
        let status = chats.claude_status();
        if result.is_ok() && status != ClaudeStatus::Ready && !cancel.cancelled() {
            return Err(error("claude_sign_in_failed", "Claude sign-in could not be confirmed"));
        }
        Ok(status)
    }).await
}

#[tauri::command]
pub fn claude_cancel_sign_in(state: State<'_, Arc<Chats>>) {
    if let Some(cancel) = state.claude.setup.lock().unwrap().signing_in.as_ref() {
        cancel.cancel();
    }
}
