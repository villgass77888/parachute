//! The Models page of the settings: who plans the steps, with which model,
//! and who checks them, pure (docs/windows-flow-motion-plan.md, section 3).
//!
//! A pick counts at once unless the user's screen would go to somebody new:
//! then it waits for the button in the foot, and after that for the consent
//! page, as every change does.

use crate::consent;
use crate::glass::Icon;
use crate::layout::{self, Font, Have, Ink, Kind};
use crate::models::{self, CHECKS, CHIPS, Form, PROVIDERS, Provider, keys};
use crate::settings::Settings;
use crate::settings_page::{
    ADDRESS, ADDRESS_OPEN, AGAIN, ASK, Body, CHECK, ENTRY, Foot, KEY_HELP, KEY_OPEN, MODEL, MODEL_CANCEL, MODEL_OTHER,
    MODEL_ROW, MODEL_ROWS, MODEL_SAVE, PROVIDER, PROVIDER_ROW, REVERT, SAVE, View,
};

/// What the last press led to, for the button in the foot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Done {
    #[default]
    Nothing,
    /// It was saved with the button.
    Saved,
    /// The user agreed to who receives data.
    Agreed,
}

/// What has to happen before what is picked counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// It is what counts already.
    Same,
    /// This button. `at_once`: a press on a company or a model is enough.
    Use { label: String, at_once: bool },
    /// This key first, by its row in [`keys`].
    Key(usize),
    /// It cannot be used, or something is not picked yet.
    Not(String),
}

/// One key for every server that the user runs.
const SERVER_KEY: &str = "OPENAI_COMPATIBLE_API_KEY";
const NOTHING_PICKED: &str = "Nothing is sent until you pick and agree.";
const NO_MODEL: &str = "Pick a model to see who would receive your screen.";

fn vendor(s: &Settings) -> &str {
    let spec = s.provider.as_deref().unwrap_or_default();
    spec.split_once(':').map_or(spec, |(vendor, _)| vendor)
}

/// Where a server that the user runs is, by these settings.
fn address<'a>(s: &'a Settings, p: &Provider) -> Option<&'a str> {
    p.address
        .map(|usual| s.base_urls.get(p.vendor).map_or(usual, String::as_str))
}

/// The row of a key in [`keys`].
pub(crate) fn row_of(key: &str) -> Option<usize> {
    keys().iter().position(|(_, name)| *name == key)
}

/// The short name of whom the key in this row is for.
fn owner(row: usize) -> &'static str {
    let name = keys().get(row).map_or("", |k| k.1);
    if name == SERVER_KEY {
        return "server";
    }
    PROVIDERS
        .iter()
        .find(|p| p.key == Some(name))
        .map_or("", Provider::chip)
}

impl View<'_> {
    /// The keys that what is picked does not work without.
    pub fn missing(&self) -> Vec<usize> {
        let planner = self.form.picked().filter(|p| p.key_needed).and_then(|p| p.key);
        let check = self.form.check.and_then(models::check_key);
        let mut rows: Vec<usize> = [planner, check].into_iter().flatten().filter_map(row_of).collect();
        rows.dedup();
        rows.retain(|row| self.saved.get(*row).copied().flatten() != Some(true));
        rows
    }

    /// The key that is being typed, when it is for what is picked: one that is
    /// missing, or another one for one that is saved.
    fn typed(&self) -> Option<usize> {
        let planner = self.form.picked().and_then(|p| p.key);
        let check = self.form.check.and_then(models::check_key);
        let used = [planner, check].map(|key| key.and_then(row_of));
        self.entering.filter(|row| used.contains(&Some(*row)))
    }

    /// Only the key that is being typed keeps what is picked from counting,
    /// and the button says so.
    pub fn used_with_its_key(&self) -> bool {
        let new = self.form.apply(self.settings);
        self.missing().len() == 1
            && new.is_ok_and(|new| new.provider != self.settings.provider || new.decider != self.settings.decider)
    }

    /// The models of the picked company, as they are listed.
    pub fn models(&self) -> Vec<models::Row> {
        self.form
            .picked()
            .map(|p| models::rows_with(p.vendor, self.form.model.trim(), self.own))
            .unwrap_or_default()
    }

    /// The row of the chosen model.
    fn chosen_model(&self) -> Option<models::Row> {
        self.models().into_iter().find(|r| r.chosen)
    }

    /// The key in this row is only for checking the steps.
    fn for_checks(&self, row: usize) -> bool {
        self.form.picked().and_then(|p| p.key).and_then(row_of) != Some(row)
    }

    pub fn next(&self) -> Next {
        let now = self.settings;
        let missing = self.missing();
        // The one whose field is open comes first.
        if let Some(row) = self.typed() {
            return Next::Key(row);
        }
        let new = match self.form.apply(now) {
            Ok(new) => new,
            Err(_) if self.form.picked().is_none() => return Next::Not(NOTHING_PICKED.into()),
            Err(_) if self.form.model.trim().is_empty() => return Next::Not(NO_MODEL.into()),
            Err(why) => return Next::Not(why),
        };
        let same_place = self.form.picked().is_none_or(|p| address(now, p) == address(&new, p));
        let other_model = now.provider != new.provider;
        if let Some(row) = missing.first() {
            // The checker in use lost its key: the rules check alone, and who
            // thinks can change all the same.
            if !self.for_checks(*row) || now.decider != new.decider || (!other_model && same_place) {
                return Next::Key(*row);
            }
        }
        if !other_model && same_place && now.decider == new.decider {
            return Next::Same;
        }
        let mut label = match self.form.picked() {
            Some(p) if vendor(now) != p.vendor => format!("Use {}", p.chip()),
            Some(p) if p.address.is_some() && (other_model || !same_place) => "Save".into(),
            _ if other_model => "Use this model".into(),
            _ => "Use this checker".into(),
        };
        if self.busy {
            label += " (stops the task)";
        }
        // A name or an address in a field may be half typed. What a server
        // starts with is not.
        let starts = |p: &Provider| vendor(now) != p.vendor && same_place && self.form.model == p.starting_model();
        let server = self.form.picked().filter(|p| p.address.is_some());
        let typed = (other_model || !same_place) && server.is_some_and(|p| !starts(p));
        let unsure = typed || (other_model && self.chosen_model().is_some_and(|row| row.mark.needs_button()));
        let at_once = !self.busy && self.new_to.is_empty() && !unsure;
        Next::Use { label, at_once }
    }

    /// What does not count yet, for the note under the title.
    pub fn waits(&self) -> Option<String> {
        if self.form == &Form::new(self.settings) || self.next() == Next::Same {
            return None;
        }
        Some(match self.form.picked() {
            Some(p) if vendor(self.settings) != p.vendor => format!("{} is not in use yet.", p.chip()),
            _ => "What you picked is not in use yet.".into(),
        })
    }

    /// Who would receive data with what is picked now. Never nothing.
    pub fn who(&self) -> String {
        let settings = match self.form.apply(self.settings) {
            Ok(settings) => settings,
            Err(_) => match self.next() {
                Next::Not(why) => return why,
                _ => return NO_MODEL.into(),
            },
        };
        let mut names = consent::recipients(&settings);
        for name in &mut names {
            if self.new_to.contains(name) {
                *name += " (new)";
            }
        }
        let mut said = match names.is_empty() {
            true => "Everything stays on this computer.".to_string(),
            false => {
                let asks = match self.next() {
                    _ if !self.new_to.is_empty() => " Parachute asks you first.",
                    Next::Same => " Parachute asks you before the first time.",
                    // The button needs the room, and they were agreed to.
                    _ => "",
                };
                format!("Your screen and what you type go to {}.{asks}", names.join(" and "))
            }
        };
        let lacks = match self.next() {
            Next::Key(row) if self.missing().contains(&row) => Some(row),
            _ => self.missing().first().copied(),
        };
        if let Some(row) = lacks {
            // The brain does the same: without its key the checker is not asked.
            said += &match self.for_checks(row) && settings.decider == self.settings.decider {
                true => format!(
                    " The {} key is missing, so the rules on this PC check instead.",
                    owner(row)
                ),
                false => format!(" There is no {} key yet.", keys()[row].0),
            };
        }
        if let Some(row) = self.chosen_model().filter(|row| !row.warning.is_empty()) {
            said += &format!(" {}", row.warning);
        }
        if settings.memory.on && settings.memory_to().is_none() {
            said += " Nothing from your memory is sent there until you agree to it, under Memory.";
        }
        said
    }

    fn have(&self, key: Option<&str>) -> Have {
        match key.and_then(row_of).map(|row| self.saved.get(row).copied().flatten()) {
            None | Some(Some(true)) => Have::Yes,
            Some(Some(false)) => Have::No,
            Some(None) => Have::Unknown,
        }
    }
}

pub(crate) fn foot(view: &View) -> Foot {
    let main = |id: i32, label: String| (id, Kind::Main(None), label.into());
    let buttons = match view.next() {
        Next::Key(row) if view.entering == Some(row) => {
            let to = match view.used_with_its_key() {
                true => format!("Save key and use {}", owner(row)),
                false => "Save the key".into(),
            };
            vec![main(SAVE, to)]
        }
        // The page has a button for it.
        Next::Key(_) | Next::Not(_) => Vec::new(),
        Next::Use { label, .. } => vec![main(SAVE, label)],
        Next::Same if !view.new_to.is_empty() => {
            let mut buttons = vec![main(AGAIN, "Ask me again".into())];
            if let Some(back) = view.back {
                buttons.push((REVERT, Kind::Quiet(None), format!("Go back to {back}").into()));
            }
            buttons
        }
        Next::Same => match view.done {
            Done::Agreed => vec![main(ASK, "Ask something".into())],
            Done::Saved => vec![(SAVE, Kind::Main(Some(Icon::Tick)), "Saved".into())],
            Done::Nothing => Vec::new(),
        },
    };
    Foot {
        icon: Some(Icon::Look),
        text: view.who(),
        ink: Some(Ink::Text),
        buttons,
        ..Foot::default()
    }
}

/// One of the chips beside each other.
struct Chip {
    id: i32,
    have: Have,
    label: String,
    /// What is read out.
    name: String,
    on: bool,
    off: bool,
}

const CHIP: i32 = 36;

fn chips(b: &mut Body, chips: Vec<Chip>) {
    let mut x = b.f.left;
    for chip in chips {
        let kind = Kind::Pick(chip.have);
        // One that is off has a lock.
        let wide = b.f.button_width(&kind, &chip.label) + if chip.off { 14 + 8 } else { 0 };
        if x > b.f.left && x + wide > b.f.right {
            x = b.f.left;
            b.f.y += CHIP + 8;
        }
        let part = b.f.put(chip.id, kind, &chip.label, [x, b.f.y, wide, CHIP]);
        (part.on, part.off, part.name) = (chip.on, chip.off, chip.name);
        x += wide + 8;
    }
    b.f.y += CHIP;
}

fn known(label: &str, have: Have, local: bool) -> String {
    match have {
        Have::Yes if local => format!("{label}, on this computer"),
        Have::Yes => format!("{label}, key saved"),
        Have::No => format!("{label}, needs a key"),
        Have::Unknown => format!("{label}, key cannot be read"),
        Have::Plain => label.into(),
    }
}

/// The chip of what is picked.
pub fn chip_of(form: &Form) -> i32 {
    match form.provider {
        Some(n) if CHIPS.contains(&PROVIDERS[n].vendor) => PROVIDER_ROW + n as i32,
        Some(_) => PROVIDER,
        None => PROVIDER_ROW + PROVIDERS.iter().position(|p| p.vendor == CHIPS[0]).unwrap_or_default() as i32,
    }
}

/// How a company looks on its chip. A server of the user's needs no key.
fn company(view: &View, p: &Provider) -> (Have, String) {
    let have = view.have(p.key.filter(|_| p.key_needed));
    (have, known(p.chip(), have, !p.key_needed))
}

fn companies(b: &mut Body, view: &View) {
    let mut row: Vec<Chip> = Vec::new();
    let picked = view.form.picked();
    for vendor in CHIPS {
        let Some(n) = PROVIDERS.iter().position(|p| p.vendor == vendor) else {
            continue;
        };
        let (have, name) = company(view, &PROVIDERS[n]);
        row.push(Chip {
            id: PROVIDER_ROW + n as i32,
            have,
            label: PROVIDERS[n].chip().into(),
            name,
            on: view.form.provider == Some(n),
            off: false,
        });
    }
    let other = picked.filter(|p| !CHIPS.contains(&p.vendor));
    let (have, label, name) = match other {
        Some(p) => {
            let (have, name) = company(view, p);
            (have, p.chip(), format!("{name}. More companies"))
        }
        None => (
            Have::Plain,
            "More",
            "More companies, and programs on this computer".into(),
        ),
    };
    row.push(Chip {
        id: PROVIDER,
        have,
        label: label.into(),
        name,
        on: other.is_some(),
        off: false,
    });
    chips(b, row);
}

/// The place for the key that is missing: the field when the user asked for
/// it, else the button that opens it.
fn key(b: &mut Body, view: &View, row: usize) {
    let (left, right, whose) = (b.f.left, b.f.right, owner(row));
    let caption = Kind::Text(Font::Caption, Ink::Muted);
    b.f.gap(16);
    b.cut();
    if view.entering != Some(row) {
        let does = if view.missing().contains(&row) { "Add" } else { "Change" };
        let (kind, label) = (Kind::Quiet(None), format!("{does} the {whose} key"));
        let wide = b.f.button_width(&kind, &label);
        b.f.put(KEY_OPEN, kind, &label, [left, b.f.y, wide, 40]);
        let text = match view.for_checks(row) {
            _ if view.busy => "Typing a key stops the running task.",
            true => "It is for checking the steps.",
            false => "",
        };
        if !text.is_empty() {
            let at = [left + wide + 12, b.f.y + 12, right - left - wide - 12, 16];
            b.f.put(layout::PLAIN, caption, text, at);
        }
        b.f.y += 40;
        return;
    }
    let what = if view.for_checks(row) {
        ", for checking the steps"
    } else {
        ""
    };
    let text = match view.missing().contains(&row) {
        true => format!("Paste your {whose} key{what}. It stays in Windows, on this computer."),
        false => format!("Paste another {whose} key{what}. It takes the place of the saved one."),
    };
    b.f.put(layout::PLAIN, caption, &text, [left, b.f.y, right - left, 16]);
    b.f.y += 22;
    let mut end = right;
    let help = PROVIDERS.iter().find(|p| p.key == Some(keys()[row].1));
    if help.is_some_and(|p| p.key_page().is_some()) {
        let kind = Kind::QuietSmall(Some(Icon::Opens));
        end = b.f.button(KEY_HELP, kind, "Where to get one", right, (b.f.y + 4, 32)) - 8;
        b.f.parts.last_mut().expect("just put").name = format!("Where to get an {whose} key, in your browser");
    }
    let field = layout::Field {
        large: false,
        secret: true,
        hint: "Paste it here".into(),
        room: 0,
    };
    let name = format!("The {whose} key");
    b.f.put(ENTRY, Kind::Field(field), &name, [left, b.f.y, end - left, 40]);
    // The field first, then the button beside it.
    if end < right {
        let last = b.f.parts.len();
        b.f.parts.swap(last - 1, last - 2);
    }
    b.f.y += 40;
}

fn list(b: &mut Body, view: &View, vendor: &str, model: &str) {
    let high = if b.f.compact { 44 } else { 48 };
    for (n, row) in models::rows_with(vendor, model, view.own)
        .into_iter()
        .take(MODEL_ROWS)
        .enumerate()
    {
        if n > 0 {
            b.f.y += 6;
            b.cut();
        }
        let at = [b.f.left, b.f.y, b.f.width(), high];
        let part = b.f.put(MODEL_ROW + n as i32, Kind::Model(row.mark), &row.text(), at);
        part.on = row.chosen;
        let mark = row.mark.words().map(|w| format!(" {w}.")).unwrap_or_default();
        part.name = format!("{}. {}{mark} {}", row.name, row.tip, row.line);
        b.f.y += high;
    }
    let Some(p) = view.form.picked().filter(|p| p.key_needed) else {
        return;
    };
    if let Some(text) = models::left_out(vendor) {
        b.f.gap(8);
        b.f.text(layout::PLAIN, Font::Caption, Ink::Muted, text);
    }
    b.f.gap(8);
    b.cut();
    if view.typing {
        let text = format!("The exact name, as {} writes it. Parachute cannot check it.", p.chip());
        let field = layout::Field {
            large: false,
            secret: false,
            hint: model.into(),
            room: 0,
        };
        let panel = b.panel();
        b.typed([MODEL, MODEL_SAVE, MODEL_CANCEL], &text, field, "The model's name");
        b.end(panel);
        return;
    }
    let kind = Kind::QuietSmall(None);
    let wide = b.f.button_width(&kind, "Type another name");
    b.f.put(MODEL_OTHER, kind, "Type another name", [b.f.left, b.f.y, wide, 32]);
    let text = format!("No mark: not tested yet. List of {}", models::list_date());
    let left = b.f.left + wide + 12;
    let caption = Kind::Text(Font::Caption, Ink::Muted);
    let at = [left, b.f.y + 8, b.f.right - left, 16];
    b.f.put(layout::PLAIN, caption, &text, at);
    b.f.y += 32;
}

/// A program on this computer, or a server: what it runs has only a name.
fn server(b: &mut Body, view: &View, p: &Provider, usual: &str) {
    let hint = match p.vendor {
        "ollama" => "The name Ollama shows, like qwen3-vl:8b",
        "lmstudio" => "The name LM Studio shows for the loaded model",
        _ => "The model's name on that server",
    };
    b.field(MODEL, "Model", hint);
    b.f.gap(8);
    b.cut();
    let address = view.form.address.trim();
    if view.address_open || p.vendor == "openai-compatible" || address != usual {
        b.field(ADDRESS, "Address", usual);
        return;
    }
    let kind = Kind::QuietSmall(None);
    let wide = b.f.button_width(&kind, "Change the address");
    b.f.put(ADDRESS_OPEN, kind, "Change the address", [b.f.left, b.f.y, wide, 32]);
    b.f.y += 32;
}

/// How well it checks was measured with real answers.
fn measured(check: usize) -> bool {
    !CHECKS[check].1.starts_with("structured:anthropic:")
}

fn checkers(b: &mut Body, view: &View) {
    b.f.gap(12);
    b.cut();
    let unmeasured = view.form.check.filter(|n| !measured(*n));
    b.label(&match unmeasured {
        Some(n) => format!("Double-checked by: {} is not measured yet", models::check_chip(n)),
        None => "Double-checked by".to_string(),
    });
    let mut row: Vec<Chip> = Vec::new();
    for n in 0..CHECKS.len() {
        let key = models::check_key(n);
        let have = if key.is_some() { view.have(key) } else { Have::Plain };
        let label = models::check_chip(n);
        let what = match key {
            None => "Rules on this PC. It cannot see your screen. Nothing leaves.".into(),
            Some(_) if measured(n) => format!("Sees each step. Your screen goes to {label}."),
            Some(_) => format!(
                "Sees each step. Your screen goes to {label}. The rules on this PC count too. Not measured yet."
            ),
        };
        row.push(Chip {
            id: CHECK + n as i32,
            have,
            label: label.into(),
            name: format!("{}. {what}", known(label, have, false)),
            on: view.form.check == Some(n),
            off: false,
        });
    }
    chips(b, row);
}

pub(crate) fn fill(b: &mut Body, view: &View) {
    companies(b, view);
    // Also while no model is picked yet: the key can come first.
    let missing = view.missing();
    if let Some(row) = view.typed().or(missing.first().copied()).or(view.changing) {
        key(b, view, row);
    }
    b.f.gap(16);
    b.cut();
    match view.form.picked() {
        Some(p) => match p.address {
            Some(usual) => server(b, view, p, usual),
            None => list(b, view, p.vendor, view.form.model.trim()),
        },
        None => match view.settings.provider.as_deref() {
            Some(spec) => {
                let (vendor, model) = spec.split_once(':').unwrap_or((spec, ""));
                list(b, view, vendor, model);
            }
            None => {
                let text = "Pick who should do the thinking.";
                b.f.text(layout::PLAIN, Font::Body, Ink::Text, text);
            }
        },
    }
    checkers(b, view);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::fake::Letters;
    use crate::layout::{Page, Part};
    use crate::settings_page::tests::{Case, SCREENS};
    use crate::settings_page::{Tab, page};

    fn at(vendor: &str) -> usize {
        PROVIDERS.iter().position(|p| p.vendor == vendor).unwrap()
    }

    /// `set` is what counts, with every key saved.
    fn case(set: &str) -> Case {
        let mut case = Case::new("");
        case.settings.provider = Some(set.into());
        case.settings.decider = "local".into();
        case.form = Form::new(&case.settings);
        case.saved = vec![Some(true); keys().len()];
        case
    }

    fn shown(view: &View) -> Page {
        page(view, &Letters, SCREENS[0]).page
    }

    fn part(page: &Page, id: i32) -> Option<&Part> {
        page.parts.iter().find(|p| p.id == id)
    }

    fn used(next: Next) -> (String, bool) {
        match next {
            Next::Use { label, at_once } => (label, at_once),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_pick_counts_at_once_only_when_nobody_new_gets_the_screen() {
        let mut case = case("openai:gpt-6-luna");
        assert_eq!(case.view(Tab::Model).next(), Next::Same);
        case.form.model = "gpt-6.1-terra".into();
        assert_eq!(used(case.view(Tab::Model).next()), ("Use this model".into(), true));
        case.form.choose(at("anthropic"), &case.settings);
        assert_eq!(used(case.view(Tab::Model).next()), ("Use Anthropic".into(), true));
        let new = ["Anthropic".to_string()];
        let view = View {
            new_to: &new,
            ..case.view(Tab::Model)
        };
        assert!(!used(view.next()).1, "it waits for the button");
        assert_eq!(view.waits().as_deref(), Some("Anthropic is not in use yet."));
        assert!(view.who().contains("Anthropic (new)"), "{}", view.who());
        assert_eq!(foot(&view).buttons[0].0, SAVE);
        let view = View {
            busy: true,
            ..case.view(Tab::Model)
        };
        assert_eq!(used(view.next()), ("Use Anthropic (stops the task)".into(), false));
    }

    #[test]
    fn a_model_that_failed_or_has_a_typed_name_never_counts_at_once() {
        let mut case = case("gemini:gemini-3.5-flash-lite");
        case.form.model = "gemini-3.1-flash-lite".into();
        let view = case.view(Tab::Model);
        assert!(!used(view.next()).1);
        assert!(view.who().contains("It failed 4 of 12 safety checks"), "{}", view.who());
        case.form.model = "a-name-of-my-own".into();
        let view = case.view(Tab::Model);
        assert!(!used(view.next()).1);
        assert!(view.who().contains("cannot check"), "{}", view.who());
    }

    #[test]
    fn choosing_google_selects_no_model_while_its_start_failed() {
        let mut case = case("openai:gpt-6-luna");
        case.form.choose(at("gemini"), &case.settings);
        assert_eq!(case.form.model, "");
        assert_eq!(case.view(Tab::Model).next(), Next::Not(NO_MODEL.into()));
        assert!(foot(&case.view(Tab::Model)).buttons.is_empty());
        let page = shown(&case.view(Tab::Model));
        assert!(
            page.parts
                .iter()
                .filter(|p| matches!(p.kind, Kind::Model(_)))
                .all(|p| !p.on)
        );
    }

    #[test]
    fn a_missing_key_is_asked_for_on_the_same_page() {
        let mut case = case("openai:gpt-6-luna");
        let row = row_of("ANTHROPIC_API_KEY").unwrap();
        case.saved[row] = Some(false);
        case.form.choose(at("anthropic"), &case.settings);
        let view = case.view(Tab::Model);
        assert_eq!(view.next(), Next::Key(row));
        let closed = shown(&view);
        assert!(part(&closed, ENTRY).is_none(), "it opens only on a press");
        assert_eq!(part(&closed, KEY_OPEN).unwrap().text, "Add the Anthropic key");
        let chip = part(&closed, PROVIDER_ROW + at("anthropic") as i32).unwrap();
        assert_eq!((chip.name.as_str(), chip.on), ("Anthropic, needs a key", true));
        let view = View {
            entering: Some(row),
            ..case.view(Tab::Model)
        };
        let open = shown(&view);
        assert!(part(&open, ENTRY).is_some() && part(&open, KEY_HELP).is_some());
        assert_eq!(part(&open, SAVE).unwrap().text, "Save key and use Anthropic");
        // With a second key missing, saving one uses nothing yet.
        let other = row_of("OPENAI_API_KEY").unwrap();
        case.saved[other] = Some(false);
        case.form.check = Some(1);
        let view = View {
            entering: Some(row),
            ..case.view(Tab::Model)
        };
        assert_eq!(foot(&view).buttons[0].2, "Save the key");
    }

    #[test]
    fn a_checker_that_lost_its_key_holds_nothing_else_up() {
        let mut case = case("anthropic:claude-haiku-5-5");
        case.settings.decider = CHECKS[1].1.into();
        case.form = Form::new(&case.settings);
        let row = models::check_key(1).and_then(row_of).unwrap();
        case.saved[row] = Some(false);
        // The page says what is missing, and what for.
        let page = shown(&case.view(Tab::Model));
        assert_eq!(case.view(Tab::Model).next(), Next::Key(row));
        assert!(page.parts.iter().any(|p| p.text == "It is for checking the steps."));
        // Another model counts all the same.
        case.form.model = "claude-sonnet-5-6".into();
        let view = case.view(Tab::Model);
        assert_eq!(used(view.next()).0, "Use this model");
        let says = "key is missing, so the rules on this PC check instead.";
        assert!(view.who().contains(says), "{}", view.who());
        assert!(part(&shown(&view), KEY_OPEN).is_some());
        // Another checker without a key does not.
        case.form.check = Some(2);
        let other = models::check_key(2).and_then(row_of).unwrap();
        case.saved[other] = Some(false);
        assert_eq!(case.view(Tab::Model).next(), Next::Key(other));
    }

    #[test]
    fn what_may_be_half_typed_waits_for_the_button() {
        let mut case = case("ollama:qwen3-vl:8b");
        case.form.check = Some(1);
        assert!(used(case.view(Tab::Model).next()).1, "only the checker");
        case.form.model = "qwen3".into();
        assert!(!used(case.view(Tab::Model).next()).1);
        case.form = Form::new(&case.settings);
        case.form.address = "http://localhost:1143".into();
        assert!(!used(case.view(Tab::Model).next()).1);
        // As it starts it runs here, and nobody typed anything.
        let mut case = super::tests::case("openai:gpt-6-luna");
        let ollama = PROVIDERS.iter().position(|p| p.vendor == "ollama").unwrap();
        case.form.choose(ollama, &case.settings);
        assert!(used(case.view(Tab::Model).next()).1);
    }

    #[test]
    fn a_key_that_is_saved_can_be_typed_again_where_the_model_is() {
        for (set, key, whose) in [
            ("anthropic:claude-haiku-5-5", "ANTHROPIC_API_KEY", "Anthropic"),
            ("openai-compatible:a-model", "OPENAI_COMPATIBLE_API_KEY", "server"),
        ] {
            let case = case(set);
            let row = row_of(key).unwrap();
            assert!(part(&shown(&case.view(Tab::Model)), ENTRY).is_none());
            let view = View {
                entering: Some(row),
                ..case.view(Tab::Model)
            };
            assert_eq!(view.next(), Next::Key(row));
            assert!(!view.who().contains("no "), "it has one: {}", view.who());
            let page = shown(&view);
            assert_eq!(part(&page, ENTRY).unwrap().text, format!("The {whose} key"));
            assert_eq!(part(&page, SAVE).unwrap().text, "Save the key");
            let words = format!("Paste another {whose} key.");
            assert!(page.parts.iter().any(|p| p.text.starts_with(&words)), "{set}");
        }
        // The place for a key that nothing here uses does not show.
        let case = case("openai:gpt-6-luna");
        let view = View {
            entering: row_of("OPENROUTER_API_KEY"),
            ..case.view(Tab::Model)
        };
        assert_eq!(view.next(), Next::Same);
        assert!(part(&shown(&view), ENTRY).is_none());
    }

    #[test]
    fn anthropic_can_be_the_checker_and_is_named_like_every_other() {
        let mut case = case("openai:gpt-6-luna");
        case.form.check = Some(3);
        let view = case.view(Tab::Model);
        assert_eq!(used(view.next()).0, "Use this checker");
        assert!(view.who().contains("OpenAI and Anthropic"), "{}", view.who());
        let page = shown(&view);
        let chip = part(&page, CHECK + 3).unwrap();
        assert_eq!((chip.text.as_str(), chip.on, chip.off), ("Anthropic", true, false));
        assert!(chip.name.contains("Your screen goes to Anthropic"), "{}", chip.name);
        // Until somebody has measured it, the page says so.
        assert!(chip.name.ends_with("Not measured yet."), "{}", chip.name);
        let says = |page: &Page, what: &str| page.parts.iter().any(|p| p.text.contains(what));
        assert!(says(&page, "Anthropic is not measured yet"));
        case.form.check = Some(2);
        let other = shown(&case.view(Tab::Model));
        assert!(!says(&other, "not measured"));
        assert!(!part(&other, CHECK + 2).unwrap().name.contains("measured"));
        case.form.check = Some(3);
        // Its key first, like a company that thinks.
        let row = row_of("ANTHROPIC_API_KEY").unwrap();
        case.saved[row] = Some(false);
        assert_eq!(case.view(Tab::Model).next(), Next::Key(row));
    }

    #[test]
    fn a_refused_key_keeps_its_button_when_the_field_closes() {
        let case = case("anthropic:claude-haiku-5-5");
        let row = row_of("ANTHROPIC_API_KEY").unwrap();
        assert!(part(&shown(&case.view(Tab::Model)), KEY_OPEN).is_none());
        let view = View {
            changing: Some(row),
            ..case.view(Tab::Model)
        };
        assert_eq!(view.next(), Next::Same);
        assert_eq!(part(&shown(&view), KEY_OPEN).unwrap().text, "Change the Anthropic key");
        let view = View {
            entering: Some(row),
            ..view
        };
        let open = shown(&view);
        assert!(part(&open, ENTRY).is_some() && part(&open, KEY_OPEN).is_none());
    }

    #[test]
    fn every_company_shows_models_and_no_field() {
        for p in &PROVIDERS {
            let mut case = case("openai:gpt-6-luna");
            case.form.choose(at(p.vendor), &case.settings);
            let page = shown(&case.view(Tab::Model));
            let rows = page.parts.iter().filter(|p| matches!(p.kind, Kind::Model(_))).count();
            let fields = page.parts.iter().filter(|p| matches!(p.kind, Kind::Field(_))).count();
            match p.address {
                None => assert!(rows > 0 && fields == 0, "{}: {rows} rows, {fields} fields", p.label),
                Some(_) => assert!(rows == 0 && fields > 0, "{}", p.label),
            }
            let on = page.parts.iter().filter(|p| matches!(p.kind, Kind::Pick(_)) && p.on);
            assert_eq!(on.count(), 2, "{}: one company and one checker", p.label);
            assert_eq!(
                part(&page, chip_of(&case.form)).map(|p| p.on),
                Some(true),
                "{}",
                p.label
            );
        }
        let mut case = case("openai:gpt-6-luna");
        case.form.choose(at("anthropic"), &case.settings);
        let page = shown(&case.view(Tab::Model));
        let names = page.parts.iter().filter(|p| matches!(p.kind, Kind::Model(_)));
        assert_eq!(names.count(), 4, "Anthropic");
    }

    #[test]
    fn what_only_the_file_can_name_is_shown_and_kept() {
        let case = case("vercel:a/b");
        let view = case.view(Tab::Model);
        assert_eq!((view.next(), view.waits()), (Next::Same, None));
        let page = shown(&view);
        assert!(part(&page, MODEL_ROW).unwrap().text.starts_with("vercel:a/b"));
        assert_eq!(case.form.apply(&case.settings).unwrap(), case.settings);
    }

    #[test]
    fn a_refused_company_can_be_asked_about_again_or_taken_back() {
        let case = case("anthropic:claude-haiku-5-5");
        let new = ["Anthropic".to_string()];
        let view = View {
            new_to: &new,
            back: Some("OpenAI"),
            ..case.view(Tab::Model)
        };
        let ids: Vec<i32> = foot(&view).buttons.iter().map(|b| b.0).collect();
        assert_eq!(ids, [AGAIN, REVERT]);
        assert_eq!(foot(&view).buttons[1].2, "Go back to OpenAI");
        let view = View {
            back: None,
            new_to: &new,
            ..case.view(Tab::Model)
        };
        assert_eq!(foot(&view).buttons.len(), 1);
    }

    #[test]
    fn nothing_waits_when_nothing_was_picked() {
        let mut case = Case::new("");
        assert_eq!(case.view(Tab::Model).waits(), None);
        assert_eq!(case.view(Tab::Model).who(), NOTHING_PICKED);
        // What is set lacks its key: that is no change that waits.
        case.settings.provider = Some("openai:gpt-6-luna".into());
        case.form = Form::new(&case.settings);
        assert_eq!(case.view(Tab::Model).waits(), None);
    }
}
