//! S14: the models Codex lists (`model/list`), a chat's pick, and what its thread really runs on.
//!
//! Codex 0.169.0 facts (Dev's probe, PR #101; `codex-schema/0.169.0/v2/ModelList*.json`, `ThreadRead*.json`):
//! - `model/list` gives each model with its supported efforts and its default effort.
//! - `turn/start` takes `model` and `effort`, for that turn and the ones after it; a later `turn/start` without them
//!   keeps them. So there are two values the screen must never mix up: the **pick** (what the chat will send with
//!   its next message) and **in use** (`model` and `reasoningEffort` of `thread/read`).
//!
//! Everything from Codex that reaches the screen goes through [`crate::workspace::plain`] and a length cap, and a
//! model or effort that is not a plain id is dropped (Security: no escape sequences, no long text). A pick is only
//! ever made from the strings of the latest list, never from what the screen sent.

use serde::Serialize;
use serde_json::Value;

use crate::workspace::plain;

/// The most models one list keeps
pub(crate) const MAX_MODELS: usize = 100;
/// The most efforts one model keeps
const MAX_EFFORTS: usize = 16;
/// Longest model id or effort word (characters)
const MAX_ID: usize = 100;
/// Longest display name and description (characters)
const MAX_NAME: usize = 100;
const MAX_NOTE: usize = 300;

/// An id Codex sends back to itself: ASCII letters and digits with `. _ - : / +`, so it can never hold a space,
/// a control character or an escape sequence.
fn plain_id(s: &str) -> Option<&str> {
    let ok = !s.is_empty() && s.chars().count() <= MAX_ID && s.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_:/+".contains(&b));
    ok.then_some(s)
}

/// Codex's words for the screen: no escape sequences or bidirectional controls, one line, cut short; `None` if empty
fn note(s: Option<&str>, max: usize) -> Option<String> {
    let one = plain(s?).split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = one.chars().take(max).collect();
    (!cut.is_empty()).then_some(cut)
}

/// One thinking effort a model supports
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffortInfo {
    /// Codex's word (`low`, `medium`, `high` …), what `turn/start` takes
    pub effort: String,
    pub description: Option<String>,
}

/// One model of the list, as the screen needs it
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    /// What `turn/start` takes as `model`
    pub id: String,
    /// `displayName`, else the id
    pub name: String,
    pub description: Option<String>,
    /// The model's own default effort, when it is one of its efforts
    pub default_effort: Option<String>,
    /// Codex's default model
    pub is_default: bool,
    /// In Codex's order; empty: the model has no effort to choose
    pub efforts: Vec<EffortInfo>,
}

impl ModelInfo {
    /// One entry of a `model/list` page; `None` for a hidden model or one without a plain id
    fn read(m: &Value) -> Option<Self> {
        if m["hidden"].as_bool().unwrap_or(false) {
            return None;
        }
        let id = plain_id(m["model"].as_str().or_else(|| m["id"].as_str())?)?.to_owned();
        let mut efforts: Vec<EffortInfo> = vec![];
        for e in m["supportedReasoningEfforts"].as_array().into_iter().flatten().take(MAX_EFFORTS) {
            let Some(effort) = e["reasoningEffort"].as_str().and_then(plain_id) else { continue };
            if !efforts.iter().any(|x| x.effort == effort) {
                efforts.push(EffortInfo { effort: effort.to_owned(), description: note(e["description"].as_str(), MAX_NOTE) });
            }
        }
        let default_effort = m["defaultReasoningEffort"].as_str().filter(|d| efforts.iter().any(|e| e.effort == *d)).map(str::to_owned);
        Some(Self {
            name: note(m["displayName"].as_str(), MAX_NAME).unwrap_or_else(|| id.clone()),
            id,
            description: note(m["description"].as_str(), MAX_NOTE),
            default_effort,
            is_default: m["isDefault"].as_bool().unwrap_or(false),
            efforts,
        })
    }

    /// The effort a model starts with: its default, else its first, else none (it has no effort to choose)
    pub fn start_effort(&self) -> Option<&str> {
        self.default_effort.as_deref().or_else(|| self.efforts.first().map(|e| e.effort.as_str()))
    }
}

/// The models of one `model/list` page, in Codex's order (duplicates by id dropped)
pub(crate) fn read_page(page: &Value, into: &mut Vec<ModelInfo>) {
    for m in page["data"].as_array().into_iter().flatten() {
        if into.len() >= MAX_MODELS {
            break;
        }
        if let Some(info) = ModelInfo::read(m)
            && !into.iter().any(|x| x.id == info.id)
        {
            into.push(info);
        }
    }
}

/// A model and effort for the next messages of a chat. `effort` is `None` for a model with no effort to choose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pick {
    pub model: String,
    pub effort: Option<String>,
}

/// The pair `(model, effort)` as the list itself spells it, if the list has that model and it supports that effort
/// (`None` effort: only for a model with no efforts). The screen's strings are only compared, never used.
pub fn checked(list: &[ModelInfo], model: &str, effort: Option<&str>) -> Option<Pick> {
    let m = list.iter().find(|m| m.id == model)?;
    match effort {
        Some(wanted) => m.efforts.iter().find(|e| e.effort == wanted).map(|e| Pick { model: m.id.clone(), effort: Some(e.effort.clone()) }),
        None => m.efforts.is_empty().then(|| Pick { model: m.id.clone(), effort: None }),
    }
}

/// The list's default model with its own start effort
pub fn default_pick(list: &[ModelInfo]) -> Option<Pick> {
    let m = list.iter().find(|m| m.is_default)?;
    Some(Pick { model: m.id.clone(), effort: m.start_effort().map(str::to_owned) })
}

/// What a chat with the saved pick `saved` sends with its next message, given the latest `list` (spec "A model
/// that's gone"): the pick if the list still has it; the list's default if the list lost it; nothing without a list
/// or without a saved pick (Codex keeps what the thread has).
pub fn sendable(list: Option<&[ModelInfo]>, saved: Option<&Pick>) -> Option<Pick> {
    let (list, saved) = (list?, saved?);
    // a pick without a level (S33: a bot's model, picked before a list came) takes that model's start level, never another model
    let effort = saved.effort.as_deref().or_else(|| list.iter().find(|m| m.id == saved.model).and_then(ModelInfo::start_effort));
    checked(list, &saved.model, effort).or_else(|| default_pick(list))
}

/// What a thread really runs on (`thread/read`: `model`, `reasoningEffort`), checked as plain ids
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InUse {
    pub model: String,
    pub effort: Option<String>,
}

impl InUse {
    /// From a `thread/read` result; `None` when it has no plain model
    pub(crate) fn read(result: &Value) -> Option<Self> {
        let thread = &result["thread"];
        let model = plain_id(thread["model"].as_str()?)?.to_owned();
        let effort = thread["reasoningEffort"].as_str().and_then(plain_id).map(str::to_owned);
        Some(Self { model, effort })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn model(id: &str, efforts: &[&str], default: &str, is_default: bool) -> Value {
        json!({ "id": id, "model": id, "displayName": id.to_uppercase(), "description": format!("about {id}"), "hidden": false, "isDefault": is_default,
            "defaultReasoningEffort": default, "supportedReasoningEfforts": efforts.iter().map(|e| json!({ "reasoningEffort": e, "description": format!("{e} thinking") })).collect::<Vec<_>>() })
    }

    fn list() -> Vec<ModelInfo> {
        let mut out = vec![];
        read_page(&json!({ "data": [model("a", &["low", "high"], "high", true), model("b", &["minimal", "low", "medium"], "low", false), model("plain", &[], "none", false)] }), &mut out);
        out
    }

    #[test]
    fn a_page_gives_each_model_its_efforts_default_and_words() {
        let l = list();
        assert_eq!(l.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["a", "b", "plain"]);
        assert_eq!(l[0].name, "A");
        assert_eq!(l[0].description.as_deref(), Some("about a"));
        assert_eq!(l[0].efforts.iter().map(|e| e.effort.as_str()).collect::<Vec<_>>(), ["low", "high"]);
        assert_eq!(l[0].efforts[1].description.as_deref(), Some("high thinking"));
        assert_eq!((l[0].default_effort.as_deref(), l[0].is_default), (Some("high"), true));
        assert_eq!(l[1].start_effort(), Some("low"));
        // a model with no efforts has none to choose: its default is not one of its efforts
        assert_eq!((l[2].efforts.len(), l[2].default_effort.as_deref(), l[2].start_effort()), (0, None, None));
    }

    #[test]
    fn a_default_effort_the_model_does_not_support_is_ignored_and_the_first_effort_starts() {
        let mut out = vec![];
        read_page(&json!({ "data": [model("m", &["low", "medium"], "xhigh", false)] }), &mut out);
        assert_eq!((out[0].default_effort.as_deref(), out[0].start_effort()), (None, Some("low")));
    }

    #[test]
    fn odd_models_and_words_from_codex_are_dropped_or_made_plain() {
        let mut out = vec![];
        let mut hidden = model("h", &["low"], "low", false);
        hidden["hidden"] = json!(true);
        let mut dirty = model("dirty", &["low"], "low", false);
        dirty["displayName"] = json!("\u{1b}[31mRed\u{1b}[0m\u{202e}name\n  with   space");
        dirty["description"] = json!("x".repeat(1000));
        read_page(
            &json!({ "data": [
                hidden,
                model("has space", &["low"], "low", false),
                model("bad\u{1b}[31m", &["low"], "low", false),
                model("", &["low"], "low", false),
                model(&"z".repeat(101), &["low"], "low", false),
                json!({ "model": 5 }),
                json!(null),
                dirty,
                model("dirty", &["low"], "low", false), // the same id again
                model("e", &["low", "bad word", "low", &"y".repeat(101), "high"], "high", false),
            ] }),
            &mut out,
        );
        assert_eq!(out.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["dirty", "e"]);
        assert_eq!(out[0].name, "Redname with space");
        assert_eq!(out[0].description.as_ref().unwrap().chars().count(), 300);
        assert_eq!(out[1].efforts.iter().map(|e| e.effort.as_str()).collect::<Vec<_>>(), ["low", "high"]);
        // not a page at all
        let mut none = vec![];
        read_page(&json!({ "data": "x" }), &mut none);
        read_page(&json!(null), &mut none);
        assert!(none.is_empty());
    }

    #[test]
    fn a_list_keeps_at_most_a_hundred_models() {
        let data: Vec<Value> = (0..250).map(|i| model(&format!("m{i}"), &["low"], "low", false)).collect();
        let mut out = vec![];
        read_page(&json!({ "data": data }), &mut out);
        assert_eq!(out.len(), 100);
    }

    #[test]
    fn a_pick_is_made_from_the_lists_own_words_and_only_if_the_list_has_it() {
        let l = list();
        assert_eq!(checked(&l, "a", Some("high")), Some(Pick { model: "a".into(), effort: Some("high".into()) }));
        assert_eq!(checked(&l, "plain", None), Some(Pick { model: "plain".into(), effort: None }));
        // a model that has efforts needs one of them; a model without efforts takes none
        for (m, e) in [("a", None), ("a", Some("xhigh")), ("a", Some("minimal")), ("plain", Some("low")), ("gone", Some("low")), ("", None), ("A", Some("high")), ("a", Some("HIGH"))] {
            assert_eq!(checked(&l, m, e), None, "{m} {e:?}");
        }
        assert_eq!(default_pick(&l), Some(Pick { model: "a".into(), effort: Some("high".into()) }));
        assert_eq!(default_pick(&[]), None);
    }

    #[test]
    fn sendable_is_the_saved_pick_while_the_list_has_it_else_the_default_and_nothing_without_a_list_or_a_pick() {
        let l = list();
        let b = Pick { model: "b".into(), effort: Some("medium".into()) };
        assert_eq!(sendable(Some(&l), Some(&b)), Some(b.clone()));
        let gone = Pick { model: "gone".into(), effort: Some("low".into()) };
        assert_eq!(sendable(Some(&l), Some(&gone)), default_pick(&l)); // the model was taken out of the list
        let bad_effort = Pick { model: "b".into(), effort: Some("high".into()) };
        assert_eq!(sendable(Some(&l), Some(&bad_effort)), default_pick(&l));
        assert_eq!(sendable(None, Some(&b)), None); // no list: nothing that was not in the latest list is sent
        assert_eq!(sendable(Some(&l), None), None); // no pick: Codex keeps what it has
        assert_eq!(sendable(Some(&[]), Some(&b)), None);
    }

    #[test]
    fn in_use_is_the_threads_model_and_effort_as_plain_ids() {
        assert_eq!(InUse::read(&json!({ "thread": { "model": "gpt-5.5", "reasoningEffort": "high" } })), Some(InUse { model: "gpt-5.5".into(), effort: Some("high".into()) }));
        assert_eq!(InUse::read(&json!({ "thread": { "model": "m", "reasoningEffort": null } })), Some(InUse { model: "m".into(), effort: None }));
        assert_eq!(InUse::read(&json!({ "thread": { "model": "m", "reasoningEffort": "bad word" } })), Some(InUse { model: "m".into(), effort: None }));
        for none in [json!({}), json!({ "thread": {} }), json!({ "thread": { "model": null } }), json!({ "thread": { "model": "a b" } }), json!({ "thread": { "model": "\u{1b}[1m" } }), json!(null)] {
            assert_eq!(InUse::read(&none), None, "{none}");
        }
    }
}
