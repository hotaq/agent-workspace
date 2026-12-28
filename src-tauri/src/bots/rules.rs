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

const EMPTY: BotsError = BotsError::Rule("a rule needs some text");
const LONG: BotsError = BotsError::Rule("a rule is at most 200 characters");
const HIDDEN: BotsError = BotsError::Rule("a rule is one line of text, with no hidden characters");
const SECRET: BotsError = BotsError::Rule("the rule looks like a password or key, so it was not saved");
const FULL: BotsError = BotsError::Rule("there are already 20 rules");
const SAME: BotsError = BotsError::Rule("that is already a rule");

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
        let Some(doc) = self.read("rules.json", BOTS_BYTES)? else { return Ok(All::new()) };
        rules_from(&doc).ok_or_else(|| Self::unsafe_at(&self.dir.join("rules.json")))
    }

    /// The lock is held by the caller
    fn write_rules(&self, all: &All) -> Result<(), BotsError> {
        self.write("rules.json", &json!({ "version": VERSION, "bots": all }), BOTS_BYTES)?;
        self.rule_writes.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    /// The writes of rules so far through this store: a chat nobody wrote in yet is told again after one
    pub(crate) fn rule_writes(&self) -> u64 {
        self.rule_writes.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn turn_rules_on(&self) {
        self.rules_on.store(true, Ordering::SeqCst);
    }

    /// The rules of `bot` (`default` too), oldest first; an error while the file is refused
    pub(crate) fn rules(&self, bot: &str) -> Result<Vec<Rule>, BotsError> {
        Ok(self.read_rules()?.remove(bot).unwrap_or_default())
    }

    /// One change of `bot`'s list: bot alive, read, change and write under one lock. Nothing is written when `edit` changed
    /// nothing.
    #[cfg_attr(not(test), allow(dead_code))] // PR 2: `rule_add` and the commands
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

    #[cfg_attr(not(test), allow(dead_code))] // PR 2
    pub(crate) fn add_rule(&self, bot: &str, text: &str) -> Result<Added, BotsError> {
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
            list.push(rule.clone());
            Ok(Added::New(rule))
        })
    }

    /// New text for rule `id`, which keeps its place
    #[cfg_attr(not(test), allow(dead_code))] // PR 2
    pub(crate) fn edit_rule(&self, bot: &str, id: &str, text: &str) -> Result<(), BotsError> {
        let text = rule_text(text)?;
        self.change_rules(bot, |list| {
            if list.iter().any(|r| r.text == text && r.id != id) {
                return Err(SAME);
            }
            list.iter_mut().find(|r| r.id == id).ok_or(BotsError::NotFound)?.text = text;
            Ok(())
        })
    }

    #[cfg_attr(not(test), allow(dead_code))] // PR 2
    pub(crate) fn delete_rule(&self, bot: &str, id: &str) -> Result<(), BotsError> {
        self.change_rules(bot, |list| {
            let at = list.iter().position(|r| r.id == id).ok_or(BotsError::NotFound)?;
            list.remove(at);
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
    /// inside its own item.
    pub(super) fn rules_block(&self, bot: &str) -> String {
        if !self.rules_on.load(Ordering::SeqCst) {
            return String::new();
        }
        let items: String = self.rules(bot).unwrap_or_default().iter().map(|r| format!("\n- Rule: {}", r.text)).collect();
        if items.is_empty() { items } else { format!("{RULES_HEADER}\n{items}") }
    }
}
