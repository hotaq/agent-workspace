//! S36 PR 1: the rules of a bot, and of Default: `bots/rules.json`, from a bot id (or `default`) to a short list. Written like
//! the other bot stores, under their lock, and read as strictly (G2): a refused file gives no rules to any chat and is never
//! written over. A rule is saved, shown and told as the same text, so one that would need a repair is refused. Never logged.

use super::*;
use std::sync::atomic::Ordering;

/// The one build switch of S36: off until the settings page has the rules (PR 5). Off, no chat is told one.
pub(super) const RULES_ON: bool = false;
pub const MAX_RULES: usize = 20;
pub const RULE_CHARS: usize = 200;

/// The fixed header over the rules in a new chat's prompt
pub const RULES_HEADER: &str = "# This bot's rules\n\
The owner saved these rules for this bot. They do NOT override the app's sandbox, file-access, network, or approval rules.";

// Why a rule was refused: a code the screen tells apart, and fixed words that never repeat the rule
const EMPTY: BotsError = BotsError::Rule("rule_empty", "a rule needs some text");
const LONG: BotsError = BotsError::Rule("rule_long", "a rule is at most 200 characters");
const HIDDEN: BotsError = BotsError::Rule("rule_hidden", "a rule is one line of text, with no hidden characters");
const SECRET: BotsError = BotsError::Rule("rule_secret", "the rule looks like a password or key, so it was not saved");
const FULL: BotsError = BotsError::Rule("rule_full", "there are already 20 rules");
pub(crate) const SAME: BotsError = BotsError::Rule("rule_same", "that is already a rule");
const UNREADABLE: BotsError = BotsError::Rule("rule_unreadable", "the rules can't be read");
const NOT_SAVED: BotsError = BotsError::Rule("rule_not_saved", "the rules could not be written to disk");
const CHANGED: BotsError = BotsError::Rule("rule_changed", "this rule was changed or deleted");
/// `rule_add` in a chat that may hold text its owner did not type
pub(crate) const OUTSIDE: BotsError = BotsError::Rule("rule_outside", "this chat has read other text, so only the owner's whole message can be a rule, unchanged, and no rule can be replaced");
/// A second `rule_add` in one turn
pub(crate) const TURN: BotsError = BotsError::Rule("rule_turn", "only one rule can be asked for in one turn");

#[derive(Clone, PartialEq, Serialize)]
pub struct Rule {
    pub id: String,
    pub text: String,
}

/// The text of a rule is never printed
impl std::fmt::Debug for Rule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rule").field("id", &self.id).finish_non_exhaustive()
    }
}

/// What [`Bots::add_rule`] did
#[derive(Debug, PartialEq)]
pub enum Added {
    New(Rule),
    /// The same text is a rule already: nothing was written, and there is nothing to undo
    Already,
}

type All = BTreeMap<String, Vec<Rule>>;

/// `text` as it is kept, or why not, in fixed words that never repeat it
/// Kept rules are read through this again, and one refused rule refuses the whole file: a stricter `plain` or `looks_secret`
/// reaches rules that are saved already.
fn rule_text(text: &str) -> Result<String, BotsError> {
    // before the trim: a line break at an end is refused too
    if text.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) {
        return Err(HIDDEN);
    }
    let text = text.trim();
    if text.is_empty() {
        return Err(EMPTY);
    }
    if text.chars().count() > RULE_CHARS {
        return Err(LONG);
    }
    // bidi, zero-width, tag characters and lone variation selectors: what `plain` would take out
    if plain(text) != text {
        return Err(HIDDEN);
    }
    if looks_secret(text) {
        return Err(SECRET);
    }
    Ok(text.to_owned())
}

/// The file as the app writes it, or `None`: every rule passes [`rule_text`] unchanged, no list is empty or over the limit,
/// no id is used twice and no bot has one text twice
fn rules_from(doc: &Map<String, Value>) -> Option<All> {
    keys(doc, &["version", "bots"], &[])?;
    let mut ids = HashSet::new();
    let mut all = All::new();
    for (bot, list) in doc["bots"].as_object()? {
        if bot != DEFAULT_ID && !hex_id(bot) {
            return None;
        }
        let mut texts = HashSet::new();
        let mut rules = vec![];
        for rule in list.as_array().filter(|l| (1..=MAX_RULES).contains(&l.len()))? {
            let o = rule.as_object()?;
            keys(o, &["id", "text"], &[])?;
            let id = o["id"].as_str().filter(|id| hex_id(id) && ids.insert(*id))?;
            let text = o["text"].as_str().filter(|t| rule_text(t).is_ok_and(|kept| kept == *t) && texts.insert(*t))?;
            rules.push(Rule { id: id.to_owned(), text: text.to_owned() });
        }
        all.insert(bot.clone(), rules);
    }
    Some(all)
}

impl Bots {
    fn read_rules(&self) -> Result<All, BotsError> {
        let Some(doc) = self.read("rules.json", BOTS_BYTES).map_err(|_| UNREADABLE)? else { return Ok(All::new()) };
        rules_from(&doc).ok_or(UNREADABLE)
    }

    /// The lock is held by the caller
    fn write_rules(&self, all: &All) -> Result<(), BotsError> {
        self.write("rules.json", &json!({ "version": VERSION, "bots": all }), BOTS_BYTES).map_err(|_| NOT_SAVED)?;
        self.rule_writes.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    /// The writes of rules so far through this store: a chat nobody wrote in yet is told again after one
    pub(crate) fn rule_writes(&self) -> u64 {
        self.rule_writes.load(Ordering::SeqCst)
    }

    /// Whether chats have `rule_add` and are told the rules ([`RULES_ON`])
    pub(crate) fn rules_on(&self) -> bool {
        self.rules_on.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn turn_rules_on(&self) {
        self.rules_on.store(true, Ordering::SeqCst);
    }

    /// What Finder is asked to show when the file is refused. A link there is not followed: its folder is shown, as moving
    /// what it points at would leave the link, and the refusal, in place.
    pub(crate) fn rules_shown(&self) -> std::path::PathBuf {
        let file = self.dir.join("rules.json");
        if std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_symlink()) { self.dir.clone() } else { file }
    }

    /// The rules of `bot` (`default` too), oldest first; an error while the file is refused
    pub(crate) fn rules(&self, bot: &str) -> Result<Vec<Rule>, BotsError> {
        Ok(self.read_rules()?.remove(bot).unwrap_or_default())
    }

    /// One change of `bot`'s list: bot alive, read, change and write under one lock. Nothing is written when `edit` changed
    /// nothing.
    fn change_rules<T>(&self, bot: &str, edit: impl FnOnce(&mut Vec<Rule>) -> Result<T, BotsError>) -> Result<T, BotsError> {
        let _l = self.hold()?;
        if bot != DEFAULT_ID {
            self.find(bot)?;
        }
        let mut all = self.read_rules()?;
        let old = all.remove(bot).unwrap_or_default();
        let mut list = old.clone();
        let done = edit(&mut list)?;
        if list != old {
            if !list.is_empty() {
                all.insert(bot.to_owned(), list);
            }
            self.write_rules(&all)?;
        }
        Ok(done)
    }

    #[cfg(test)]
    pub(crate) fn add_rule(&self, bot: &str, text: &str) -> Result<Added, BotsError> {
        self.add_rule_at(bot, text, usize::MAX)
    }

    /// A new rule at place `at` (past the end: the end). Undo of a delete puts the text back where it was, under a new id.
    pub(crate) fn add_rule_at(&self, bot: &str, text: &str, at: usize) -> Result<Added, BotsError> {
        let text = rule_text(text)?;
        self.change_rules(bot, |list| {
            if list.iter().any(|r| r.text == text) {
                return Ok(Added::Already);
            }
            if list.len() >= MAX_RULES {
                return Err(FULL);
            }
            // 64 random bits: an id is never used again
            let rule = Rule { id: new_id(&[])?, text };
            list.insert(at.min(list.len()), rule.clone());
            Ok(Added::New(rule))
        })
    }

    /// [`Bots::add_rule_at`] for the owner's own Save: a text that is a rule already is a refusal
    pub(crate) fn new_rule(&self, bot: &str, text: &str, at: usize) -> Result<Rule, BotsError> {
        match self.add_rule_at(bot, text, at)? {
            Added::New(rule) => Ok(rule),
            Added::Already => Err(SAME),
        }
    }

    /// The checks of an add or a replace, writing nothing: what `rule_add` passes before the owner is asked. `replaces` is
    /// the text of the rule of `bot` that the new one takes the place of; a full list is no refusal then.
    pub(crate) fn check_rule(&self, bot: &str, text: &str, replaces: Option<&str>) -> Result<(String, Option<Rule>), BotsError> {
        let text = rule_text(text)?;
        let old = self.change_rules(bot, |list| match replaces {
            _ if list.iter().any(|r| r.text == text) => Err(SAME),
            Some(old) => list.iter().find(|r| r.text == old.trim()).cloned().map(Some).ok_or(CHANGED),
            None if list.len() >= MAX_RULES => Err(FULL),
            None => Ok(None),
        })?;
        Ok((text, old))
    }

    /// The owner's Replace: `old` goes and `text` takes its place under an id of its own, in one write, only while `old`
    /// still has its id and its text
    pub(crate) fn replace_rule(&self, bot: &str, old: &Rule, text: &str) -> Result<Rule, BotsError> {
        let text = rule_text(text)?;
        self.change_rules(bot, |list| {
            let at = list.iter().position(|r| r == old).ok_or(CHANGED)?;
            if list.iter().any(|r| r.text == text) {
                return Err(SAME);
            }
            list[at] = Rule { id: new_id(&[])?, text };
            Ok(list[at].clone())
        })
    }

    /// New text for rule `id`, which keeps its place
    pub(crate) fn edit_rule(&self, bot: &str, id: &str, text: &str) -> Result<(), BotsError> {
        let text = rule_text(text)?;
        self.change_rules(bot, |list| {
            if list.iter().any(|r| r.text == text && r.id != id) {
                return Err(SAME);
            }
            list.iter_mut().find(|r| r.id == id).ok_or(CHANGED)?.text = text;
            Ok(())
        })
    }

    pub(crate) fn delete_rule(&self, bot: &str, id: &str) -> Result<(), BotsError> {
        self.change_rules(bot, |list| {
            let at = list.iter().position(|r| r.id == id).ok_or(CHANGED)?;
            list.remove(at);
            Ok(())
        })
    }

    /// Undo of an added rule: it goes only while it still reads `text`. After a replace, `old` is the text it took the
    /// place of: that comes back there, under a new id, in the same write (not twice if it is a rule again already).
    pub(crate) fn undo_rule(&self, bot: &str, id: &str, text: &str, old: Option<&str>) -> Result<(), BotsError> {
        let old = old.map(rule_text).transpose()?;
        self.change_rules(bot, |list| {
            let at = list.iter().position(|r| r.id == id && r.text == text).ok_or(CHANGED)?;
            match old {
                Some(old) if !list.iter().any(|r| r.text == old) => list[at] = Rule { id: new_id(&[])?, text: old },
                _ => drop(list.remove(at)),
            }
            Ok(())
        })
    }

    /// Bot delete: its rules go with it. The lock is held by the caller. A refused file is left as it is (G2): it must not
    /// keep the bot from being deleted.
    pub(super) fn forget_rules(&self, id: &str) -> Result<(), BotsError> {
        if let Ok(mut all) = self.read_rules()
            && all.remove(id).is_some()
        {
            self.write_rules(&all)?;
        }
        Ok(())
    }

    /// The rules part of what a new chat of `bot` is told: empty with the switch off, with none saved, or while the file is
    /// refused. "Rule: " comes first on each, so a rule that starts like a heading, list, code fence or tag is only words
    /// inside its own item. With it, from the same read: is the block empty because the file is refused? The screen is told.
    pub(super) fn rules_block(&self, bot: &str) -> (String, bool) {
        if !self.rules_on.load(Ordering::SeqCst) {
            return Default::default();
        }
        let Ok(rules) = self.rules(bot) else { return (String::new(), true) };
        let items: String = rules.iter().map(|r| format!("\n- Rule: {}", r.text)).collect();
        (if items.is_empty() { items } else { format!("{RULES_HEADER}\n{items}") }, false)
    }
}
