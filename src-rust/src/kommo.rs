//! Kommo / amoCRM work in a tenant build, checked per step where the review
//! card is built. Every input step gets a card. A change's card names the
//! lead, the field and the new value; a step whose lead, field or effect
//! cannot be read refuses, and nothing is clicked in its place. Kommo is only
//! ever used through the browser: this module has no HTTP client.
use crate::{
    guard::Redactor,
    model::{Action, Frame, Gesture, Target, WindowInfo},
    platform::BrowserLink,
    tenant::Permissions,
    whatsapp::Gate,
};
use regex::Regex;
use std::sync::{LazyLock, Mutex};

pub const NO_LEAD: &str =
    "This Kommo screen looks different from what I know: I could not read which lead is open, so I changed nothing.";
pub const NO_FIELD: &str =
    "This Kommo screen looks different from what I know: I could not read which field this is, so I changed nothing.";
pub const UNKNOWN_CONTROL: &str =
    "This Kommo screen looks different from what I know: I cannot tell what this control changes, so I did not use it.";
pub const NO_ENTER: &str =
    "In Kommo I keep changes with the page's own button, never Enter, so I stopped here.";
pub const NO_KEY: &str =
    "That key could change a Kommo field in a way I cannot show you first, so I stopped here.";
pub const NO_LINES: &str =
    "I only type plain text into a Kommo field, with no line breaks, tabs or other control characters, so I stopped here.";
pub const NO_DRAG: &str =
    "I do not drag leads in Kommo: I open the lead and change its stage there, so I stopped here.";
pub const NOTHING_TO_SAVE: &str =
    "I made no change on this lead for that button to keep, so I did not press it.";
pub const NOT_EXACT: &str =
    "The Kommo field does not hold exactly what I typed, so I stopped before anything could keep it: check the lead yourself.";
pub const NO_RELAY: &str =
    "This would send a message to the patient from Kommo, and this clinic does not let me send messages, so I stopped here.";
pub const NO_ADDRESS: &str =
    "I could not read this page's address, so I did not change anything on it.";
pub const PAGE_CHANGED: &str = "The Kommo page changed after the card, so I discarded the step.";
pub const NO_LEAVE: &str =
    "Kommo still holds a change I made that is not saved, so I did not leave the lead: save it or check it first.";
pub const MASKED: &str =
    "The Kommo change holds a value I only show masked, so I stopped before it: make this change yourself.";

/// Keys that only move around or leave the page.
const LOOK_KEYS: [&str; 10] = [
    "find",
    "copy",
    "escape",
    "tab",
    "select_all",
    "address_bar",
    "new_tab",
    "reload",
    "back",
    "forward",
];

/// Buttons that keep the changes made on a lead, or post the composer.
static KEEP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:save|send|add|set|create|kaydet|gönder|ekle|oluştur|сохранить|отправить|добавить|поставить)\b").unwrap()
});
/// Labels that change a lead, whatever address their link has.
static CHANGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:delete|remove|close|won|lost|archive|merge|complete|clear|sil|kaldır|kapat|kazanıldı|kaybedildi|arşiv|birleştir|tamamla|temizle|удалить|закрыть)\b").unwrap()
});
/// Composer modes that write on the lead, not to the patient.
static NOTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:notes?|tasks?|not|notlar|görev|görevler|примечание|задача)$").unwrap()
});
const LIST_ROLES: [&str; 6] = [
    "AXPopUpButton",
    "AXComboBox",
    "AXMenuButton",
    "combobox",
    "popupbutton",
    "listbox",
];
const LINK_ROLES: [&str; 4] = ["link", "AXLink", "tab", "AXTab"];
/// Controls that change a value where they sit.
const CHOICE_ROLES: [&str; 10] = [
    "AXCheckBox",
    "checkbox",
    "AXRadioButton",
    "radio",
    "switch",
    "AXMenuItem",
    "menuitem",
    "option",
    "grid",
    "ocr",
];
/// Labels that delete: refused on a page that may be Kommo.
static DESTROY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:delete|trash|remove|sil|çöp|kaldır|удалить)\b").unwrap()
});

/// What the seam read for this step.
pub struct Page<'a> {
    /// See `lead`.
    pub lead: Option<&'a str>,
    pub address: Option<&'a str>,
    /// The window's editable values, read when `Ledger::reads_fields`.
    pub fields: &'a [String],
    /// The page's links, read when `reads_links`.
    pub links: &'a [BrowserLink],
}

/// What this run changed on Kommo leads and has not kept yet, the list the
/// last step opened, the typing still to check, and the page the last card
/// was built on. One per run: a denied card ends the run and drops it.
#[derive(Default)]
pub struct Ledger(Mutex<State>);
#[derive(Default)]
struct State {
    list: Option<String>,
    edits: Vec<Edit>,
    check: Option<Check>,
    page: Option<(WindowInfo, Option<String>)>,
}
struct Edit {
    lead: String,
    field: String,
    value: String,
    /// Typed into the feed's composer: posted by its button, not by Save.
    composer: bool,
}
/// A Type, checked at the next step: the window's values then must differ
/// from `before` by exactly one new value, the typed text.
struct Check {
    text: String,
    before: Vec<String>,
}

impl Ledger {
    /// Whether the gate needs the window's field values for `a`.
    pub fn reads_fields(&self, a: &Action) -> bool {
        matches!(a.gesture, Gesture::Type { .. })
            || keeps(a)
            || self.0.lock().unwrap().check.is_some()
    }
    /// The page a card was built on, checked again once it is allowed.
    pub fn expect(&self, window: WindowInfo, address: Option<String>) {
        self.0.lock().unwrap().page = Some((window, address));
    }
    pub fn expected(&self) -> Option<(WindowInfo, Option<String>)> {
        self.0.lock().unwrap().page.take()
    }
    /// Whether this run left a change in Kommo that is not kept yet, or
    /// typing not yet checked.
    pub fn pending(&self) -> bool {
        let state = self.0.lock().unwrap();
        !state.edits.is_empty() || state.check.is_some()
    }
    pub fn checking(&self) -> bool {
        self.0.lock().unwrap().check.is_some()
    }
    /// Right after a Type lands: whether `fields` show exactly the typed
    /// text added. The check stays pending when they do not.
    pub fn typed_exactly(&self, fields: &[String]) -> bool {
        let mut state = self.0.lock().unwrap();
        let Some(check) = &state.check else {
            return true;
        };
        let ok = exact(&check.before, fields, &check.text);
        if ok {
            state.check = None;
        }
        ok
    }
}

/// The open lead: "Lead #<id>" from a `/leads/detail/<id>` address, with the
/// page title's name as a hint only when the title ends in a Kommo marker.
/// `None` anywhere else. The id never comes from the title.
pub fn lead(title: &str, address: Option<&str>) -> Option<String> {
    static DETAIL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^/leads/detail/(\d+)/?$").unwrap());
    static MARKED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:\(\d+\)\s*)?(.+?)\s+[-|–—]\s+(?:kommo|amocrm)\b").unwrap()
    });
    static GENERIC: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(?:leads?|deals?|kommo|amocrm|сделк\S*|\d+)$").unwrap());
    let url = reqwest::Url::parse(address?).ok()?;
    let id = DETAIL.captures(url.path())?[1].to_string();
    let name = MARKED
        .captures(title)
        .map(|c| c[1].trim().to_string())
        .filter(|n| !GENERIC.is_match(n) && !n.contains(['#', '"']));
    Some(match name {
        Some(name) => format!("Lead #{id} \"{name}\" (name from title, unconfirmed)"),
        None => format!("Lead #{id}"),
    })
}

/// A page whose address cannot be read shows Kommo when its text names it.
pub fn signs(f: &Frame) -> bool {
    let named = |s: &str| {
        let s = s.to_lowercase();
        s.contains("kommo") || s.contains("amocrm")
    };
    f.spans.iter().any(|s| named(&s.text)) || f.targets.iter().any(|t| named(&t.label))
}

/// Whether `a` keeps changes or posts the composer.
pub fn keeps(a: &Action) -> bool {
    matches!(a.gesture, Gesture::Click) && !a.target.editable && KEEP.is_match(&a.target.label)
}

/// Whether the gate needs the page's links for `a`.
pub fn reads_links(a: &Action) -> bool {
    matches!(a.gesture, Gesture::Click) && LINK_ROLES.contains(&a.target.role.as_str())
}

fn on_row(r: crate::model::Rect, t: &Target) -> bool {
    (r.center().1 - t.rect.center().1).abs() <= t.rect.h / 2.
}

/// The field `t` belongs to: the nearest text left of it on its row (the
/// field's name in Kommo's two columns), else its own label.
pub fn field_name(f: &Frame, t: &Target) -> Option<String> {
    let beside = f
        .spans
        .iter()
        .map(|s| (s.text.as_str(), s.rect))
        .chain(
            f.targets
                .iter()
                .filter(|o| !o.editable && o.rect != t.rect)
                .map(|o| (o.label.as_str(), o.rect)),
        )
        .filter(|(text, r)| {
            let right = r.x + r.w;
            on_row(*r, t)
                && right <= t.rect.x + 4.
                && right >= t.rect.x - 400.
                && text.chars().any(char::is_alphanumeric)
                && text.trim().chars().count() <= 60
        })
        .max_by(|x, y| (x.1.x + x.1.w).total_cmp(&(y.1.x + y.1.w)))
        .map(|(text, _)| text.trim().trim_end_matches(':').trim().to_string());
    let own = t.label.trim();
    beside.or_else(|| {
        (!own.is_empty() && !own.eq_ignore_ascii_case("text field")).then(|| own.to_string())
    })
}

/// The composer a keep button posts: the nearest field left of it on its row.
fn composer_of<'a>(f: &'a Frame, button: &Target) -> Option<&'a Target> {
    f.targets
        .iter()
        .filter(|t| {
            t.editable && t.rect.x + t.rect.w <= button.rect.x + 4. && on_row(t.rect, button)
        })
        .max_by(|x, y| (x.rect.x + x.rect.w).total_cmp(&(y.rect.x + y.rect.w)))
}

/// Whether field `t` is a composer: a keep button sits right of it on its row.
fn is_composer(f: &Frame, t: &Target) -> bool {
    f.targets.iter().any(|b| {
        !b.editable
            && KEEP.is_match(&b.label)
            && composer_of(f, b).is_some_and(|c| c.rect == t.rect)
    })
}

/// Whether clicking link `t` leaves for another page. The page's link list
/// has no positions, so the click must be the only link on screen with its
/// label, and that label must belong to exactly one page link, which sits
/// in a navigation area or goes to a page other than this one. A label that
/// names a change never counts.
fn navigates(page: &Page, f: &Frame, t: &Target) -> bool {
    let label = t.label.trim();
    if label.is_empty() || CHANGE.is_match(label) {
        return false;
    }
    let same = |l: &str| l.trim().eq_ignore_ascii_case(label);
    let on_screen = f
        .targets
        .iter()
        .filter(|o| LINK_ROLES.contains(&o.role.as_str()) && same(&o.label))
        .count();
    let here = page.address.and_then(|a| reqwest::Url::parse(a).ok());
    let leaves = |url: &str| {
        let Ok(u) = reqwest::Url::parse(url) else {
            return false;
        };
        matches!(u.scheme(), "http" | "https")
            && here
                .as_ref()
                .is_none_or(|h| (h.host_str(), h.path()) != (u.host_str(), u.path()))
    };
    match page
        .links
        .iter()
        .filter(|l| same(&l.label))
        .collect::<Vec<_>>()[..]
    {
        [link] => on_screen == 1 && (link.navigation || leaves(&link.url)),
        _ => false,
    }
}

/// Whether `after` holds exactly the values of `before` plus `text`: the
/// typed field was empty, and nothing else changed. Empty values are
/// ignored (Windows lists empty fields, macOS does not).
fn exact(before: &[String], after: &[String], text: &str) -> bool {
    let minus = |a: &[String], b: &[String]| {
        let mut rest: Vec<&String> = b.iter().filter(|v| !v.trim().is_empty()).collect();
        a.iter()
            .filter(|v| !v.trim().is_empty())
            .filter(|v| match rest.iter().position(|r| r == v) {
                Some(i) => {
                    rest.remove(i);
                    false
                }
                None => true,
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    minus(before, after).is_empty() && minus(after, before) == [text]
}

/// The step `a` on Kommo window `f`, under permissions `p`.
pub fn gate(p: &Permissions, page: &Page, f: &Frame, a: &Action, ledger: &Ledger) -> Gate {
    let mut state = ledger.0.lock().unwrap();
    if let Some(check) = state.check.take() {
        if !exact(&check.before, page.fields, &check.text) {
            return Gate::Refuse(NOT_EXACT);
        }
    }
    let list = state.list.take();
    let lead = page.lead;
    let t = &a.target;
    match &a.gesture {
        Gesture::OpenUrl { .. } | Gesture::OpenApp { .. } => Gate::Pass,
        Gesture::Scroll { .. } => state.look(lead, "scroll"),
        Gesture::Shortcut { key } if LOOK_KEYS.contains(&key.as_str()) => {
            state.look(lead, &format!("press {key}"))
        }
        Gesture::Enter | Gesture::Type { submit: true, .. } => Gate::Refuse(NO_ENTER),
        Gesture::Shortcut { key } if key == "enter" => Gate::Refuse(NO_ENTER),
        Gesture::Shortcut { .. } => Gate::Refuse(NO_KEY),
        Gesture::Drag { .. } => Gate::Refuse(NO_DRAG),
        Gesture::Double => Gate::Refuse(UNKNOWN_CONTROL),
        Gesture::Type { text, .. } => {
            if text.chars().any(char::is_control) {
                return Gate::Refuse(NO_LINES);
            }
            let Some(lead) = lead else {
                return Gate::Refuse(NO_LEAD);
            };
            let Some(field) = field_name(f, t) else {
                return Gate::Refuse(NO_FIELD);
            };
            state.check = Some(Check {
                text: text.clone(),
                before: page.fields.to_vec(),
            });
            state.set(lead, field, text, true, is_composer(f, t))
        }
        Gesture::Click if t.editable => {
            let field = field_name(f, t).unwrap_or_else(|| "a field".into());
            state.look(lead, &format!("click into {field}"))
        }
        Gesture::Click => {
            let label = t.label.trim();
            let list_role = LIST_ROLES.contains(&t.role.as_str());
            if let Some(field) = list.filter(|_| !list_role) {
                // A choice in the list the last step opened.
                let Some(lead) = lead else {
                    return Gate::Refuse(NO_LEAD);
                };
                if label.is_empty() || matches!(t.role.as_str(), "grid" | "ocr") {
                    return Gate::Refuse(UNKNOWN_CONTROL);
                }
                return state.set(lead, field, label, false, false);
            }
            if KEEP.is_match(label) {
                return state.keep(p, lead, f, t);
            }
            if LINK_ROLES.contains(&t.role.as_str()) {
                return if navigates(page, f, t) {
                    state.look(lead, &format!("open \"{label}\", another page"))
                } else {
                    Gate::Refuse(UNKNOWN_CONTROL)
                };
            }
            if list_role && !label.is_empty() {
                let field = field_name(f, t)
                    .filter(|name| name != label)
                    .unwrap_or_else(|| format!("the list showing \"{label}\""));
                let card = state.look(lead, &format!("open {field}"));
                state.list = Some(field);
                return card;
            }
            Gate::Refuse(UNKNOWN_CONTROL)
        }
    }
}

/// A browser page whose address cannot be read and that shows no Kommo
/// sign may still be Kommo (`patient_window` fails closed there): a step
/// that could change a lead refuses. Scrolling, keys that only move, a
/// click into a field, an ordinary button and Space pass, as WhatsApp's
/// unknown-page rule requires; a link follows the link rule.
pub fn gate_unknown(page: &Page, f: &Frame, a: &Action) -> Gate {
    let t = &a.target;
    let changes = match &a.gesture {
        Gesture::Type { .. } | Gesture::Double | Gesture::Drag { .. } => true,
        Gesture::Shortcut { key } => !LOOK_KEYS.contains(&key.as_str()) && key != "space",
        Gesture::Click if t.editable => false,
        Gesture::Click if reads_links(a) => {
            return if navigates(page, f, t) {
                Gate::Pass
            } else {
                Gate::Refuse(UNKNOWN_CONTROL)
            };
        }
        Gesture::Click => {
            keeps(a)
                || DESTROY.is_match(&t.label)
                || CHOICE_ROLES.contains(&t.role.as_str())
                || LIST_ROLES.contains(&t.role.as_str())
        }
        _ => false,
    };
    if changes {
        Gate::Refuse(NO_ADDRESS)
    } else {
        Gate::Pass
    }
}

impl State {
    /// The unsaved field changes on `lead` other than `except`: Kommo may
    /// keep them when the focus leaves a field.
    fn pending(&self, lead: Option<&str>, except: Option<&str>) -> Vec<&Edit> {
        self.edits
            .iter()
            .filter(|e| {
                Some(e.lead.as_str()) == lead && !e.composer && Some(e.field.as_str()) != except
            })
            .collect()
    }

    /// A card, with the unsaved changes this step may also save.
    fn card(
        &self,
        lead: Option<&str>,
        except: Option<&str>,
        label: String,
        details: String,
    ) -> Gate {
        let pending = self.pending(lead, except);
        if pending.is_empty() {
            return Gate::Card { label, details };
        }
        let short: Vec<String> = pending
            .iter()
            .map(|e| format!("{} = \"{}\"", e.field, e.value))
            .collect();
        let long: Vec<String> = pending
            .iter()
            .map(|e| format!("- {}: {}", e.field, e.value))
            .collect();
        Gate::Card {
            label: format!("{label}; may also save {}", short.join(", ")),
            details: format!(
                "{details}\nThis step may also save these unsaved changes:\n{}",
                long.join("\n")
            ),
        }
    }

    /// A step that changes no field.
    fn look(&self, lead: Option<&str>, what: &str) -> Gate {
        let on = lead.map_or_else(|| "with no lead open".into(), |l| format!("on {l}"));
        self.card(
            lead,
            None,
            format!("Kommo: {what} {on}, no field changes"),
            format!("In Kommo, {what} {on}. No field changes."),
        )
    }

    /// A field given a value: its card, and the edit kept for the button
    /// that saves or posts it. Typing lands after any text the field holds,
    /// and the card says so; a choice from a list replaces the value.
    fn set(&mut self, lead: &str, field: String, value: &str, typed: bool, composer: bool) -> Gate {
        self.edits.retain(|e| e.lead != lead || e.field != field);
        let unsent = if composer { ", not sent yet" } else { "" };
        let (label, details) = if typed {
            (
                format!("Kommo: in {field} on {lead}, add \"{value}\" after any text the field already holds{unsent}"),
                format!("In Kommo, on {lead}:\nField: {field}\nAdds: {value}\nafter any text the field already holds{unsent}."),
            )
        } else {
            (
                format!("Kommo: set {field} to \"{value}\" on {lead}"),
                format!("In Kommo, on {lead}:\nField: {field}\nNew value: {value}"),
            )
        };
        let card = self.card(Some(lead), Some(&field), label, details);
        self.edits.push(Edit {
            lead: lead.into(),
            field,
            value: value.into(),
            composer,
        });
        card
    }

    /// Button `b` keeps this run's changes on `lead`, or posts its composer.
    fn keep(&mut self, p: &Permissions, lead: Option<&str>, f: &Frame, b: &Target) -> Gate {
        let Some(lead) = lead else {
            return Gate::Refuse(NO_LEAD);
        };
        let button = b.label.trim();
        let composer = composer_of(f, b);
        let (kept, rest): (Vec<Edit>, Vec<Edit>) = std::mem::take(&mut self.edits)
            .into_iter()
            .partition(|e| e.lead == lead && e.composer == composer.is_some());
        self.edits = rest;
        if kept.is_empty() {
            return Gate::Refuse(NOTHING_TO_SAVE);
        }
        let Some(composer) = composer else {
            let short: Vec<String> = kept
                .iter()
                .map(|e| format!("{} = \"{}\"", e.field, e.value))
                .collect();
            let long: Vec<String> = kept
                .iter()
                .map(|e| format!("Field: {}\nNew value: {}", e.field, e.value))
                .collect();
            return Gate::Card {
                label: format!("Kommo: {button} on {lead}: {}", short.join("; ")),
                details: format!(
                    "In Kommo, press {button} on {lead}, which keeps:\n{}\n{button} also stores any other unsaved change on this lead, including any I did not make.",
                    long.join("\n")
                ),
            };
        };
        // The composer's mode as the page shows it now, not when typed.
        let mode = field_name(f, composer).unwrap_or_default();
        if !NOTE.is_match(&mode) && !(p.patient_text && p.whatsapp.send_each) {
            return Gate::Refuse(NO_RELAY);
        }
        let text: Vec<&str> = kept.iter().map(|e| e.value.as_str()).collect();
        let text = text.join("\n");
        let what = if NOTE.is_match(&mode) {
            "writes it on the lead"
        } else {
            "sends it to the patient's chat"
        };
        self.card(
            Some(lead),
            None,
            format!("Kommo: {button} in {mode} on {lead}: \"{text}\""),
            format!("In Kommo, press {button} in {mode} on {lead}, which {what}:\n{text}"),
        )
    }
}

/// A card the redactor would show changed refuses: the approval must see
/// exactly the lead, field and value that go into Kommo.
pub fn masked(r: &Redactor, (label, details): &(String, String)) -> bool {
    r.display(label) != *label || r.display(details) != *details
}
