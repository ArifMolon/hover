//! A tenant's WhatsApp send modes, checked per step where the review card is
//! built. Mode A (`draft`) types into the message box and never sends; mode B
//! (`send_each`) sends after a card that names the open chat and holds the
//! full message, one card per send. `guard::judge` is not consulted or changed.
use crate::{
    guard::Redactor,
    model::{Action, Frame, Gesture, Rect, Review, Target},
    tenant::{Permissions, NO_PATIENT_TEXT},
};
use regex::Regex;
use std::sync::LazyLock;

pub const NO_WHATSAPP: &str =
    "WhatsApp messages are switched off for this clinic, so I did not write or send anything.";
pub const DRAFT_ONLY: &str =
    "This clinic allows WhatsApp drafts only, so I never press Send: check the message and send it yourself.";
pub const NO_TAB: &str =
    "I do not move the focus in WhatsApp unless this clinic allows sending, so I stopped here.";
pub const NO_CHAT: &str =
    "I could not read which WhatsApp chat is open, so I did not send anything.";
pub const NO_BOX: &str =
    "I could not read the one message in the WhatsApp box, so I did not send anything.";
pub const BOX_NOT_EMPTY: &str =
    "The WhatsApp message box already holds text, so I did not send: I only send exactly what the card shows.";
pub const NOT_THE_BOX: &str =
    "I only send from the WhatsApp message box, so I did not send anything.";
pub const TOO_LONG: &str =
    "The WhatsApp message is too long for me to read whole, so I did not send it.";
pub const NO_ADDRESS: &str =
    "I could not read this page's address, so I did not send anything from it.";
pub const NO_PREFILL: &str =
    "This clinic does not allow WhatsApp drafts, so I did not open a chat with a message filled in.";

pub const MASKED: &str =
    "The WhatsApp message holds a value I only show masked, so I stopped before it: check it and send it yourself.";

/// Longer box values may have been cut when read (the platforms cut at 1600).
pub(crate) const MAX_MESSAGE: usize = 1500;

#[derive(Debug, PartialEq)]
pub enum Gate {
    /// Not a message step: today's path.
    Pass,
    /// Show this card, even where the guard would allow the step.
    Card {
        label: String,
        details: String,
    },
    Refuse(&'static str),
}

#[derive(PartialEq)]
enum Kind {
    Other,
    Tab,
    Draft,
    Send,
}

/// The message box: the lowest editable field.
pub fn message_box(f: &Frame) -> Option<&Target> {
    f.targets
        .iter()
        .filter(|t| t.editable)
        .max_by(|x, y| x.rect.y.total_cmp(&y.rect.y))
}

fn in_box(f: &Frame, t: &Target) -> bool {
    message_box(f).is_some_and(|b| b.rect == t.rect)
}

/// The composer row: the message box's height, widened by half of it above
/// and below, at or right of the box.
fn composer_row(f: &Frame, r: Rect) -> bool {
    let (x, y) = r.center();
    message_box(f).is_some_and(|b| {
        let b = b.rect;
        y >= b.y - b.h / 2. && y <= b.y + b.h * 1.5 && x >= b.x
    })
}

static SEND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*(?:send|gönder)\b").unwrap());

fn kind(f: &Frame, a: &Action) -> Kind {
    let t = &a.target;
    match &a.gesture {
        Gesture::Enter | Gesture::Type { submit: true, .. } => Kind::Send,
        Gesture::Shortcut { key } => match key.as_str() {
            "enter" | "space" => Kind::Send,
            "tab" => Kind::Tab,
            "paste" if t.role == "window" || in_box(f, t) => Kind::Draft,
            _ => Kind::Other,
        },
        Gesture::Type { .. } if in_box(f, t) => Kind::Draft,
        Gesture::Click | Gesture::Double
            if !t.editable && (SEND.is_match(&t.label) || composer_row(f, t.rect)) =>
        {
            Kind::Send
        }
        _ => Kind::Other,
    }
}

/// Whether `a` may send a message: the gate then needs the box's text.
pub fn sends(f: &Frame, a: &Action) -> bool {
    kind(f, a) == Kind::Send
}

/// The step `a` on WhatsApp window `f`, under permissions `p`. `fields` are
/// the window's editable values, read for a send. Mode A turns a
/// type-and-send into a type.
pub fn gate(p: &Permissions, f: &Frame, fields: &[String], a: &mut Action) -> Gate {
    let kind = kind(f, a);
    if kind == Kind::Other {
        return Gate::Pass;
    }
    if !p.patient_text {
        return Gate::Refuse(NO_PATIENT_TEXT);
    }
    let modes = &p.whatsapp;
    if kind == Kind::Tab {
        return if modes.send_each {
            Gate::Pass
        } else {
            Gate::Refuse(NO_TAB)
        };
    }
    if !modes.draft && !modes.send_each {
        return Gate::Refuse(NO_WHATSAPP);
    }
    let chat = open_chat(f);
    if let Gesture::Type { text, submit } = &mut a.gesture {
        if *submit && !in_box(f, &a.target) {
            return Gate::Refuse(NOT_THE_BOX);
        }
        *submit &= modes.send_each;
        if !*submit {
            return draft(chat.as_deref(), text);
        }
    }
    if kind == Kind::Draft {
        return draft(chat.as_deref(), "(the clipboard's contents)");
    }
    if !modes.send_each {
        return Gate::Refuse(DRAFT_ONLY);
    }
    match outgoing(f, fields, a) {
        Err(why) => Gate::Refuse(why),
        Ok((chat, text)) => Gate::Card {
            label: format!("Send on WhatsApp to {chat}"),
            details: format!("Send in the WhatsApp chat with {chat}:\n{text}"),
        },
    }
}

/// The open chat and the exact message send step `a` puts in it: the Type's
/// text into an empty box, or the box's one value. Mode B shows them on its
/// card; mode C compares them with the list item.
pub fn outgoing(
    f: &Frame,
    fields: &[String],
    a: &Action,
) -> Result<(String, String), &'static str> {
    let chat = open_chat(f).ok_or(NO_CHAT)?;
    let text = match &a.gesture {
        Gesture::Type { .. } if fields.iter().any(|v| !v.trim().is_empty()) => {
            return Err(BOX_NOT_EMPTY)
        }
        Gesture::Type { text, .. } => text,
        _ => match fields {
            [one] if !one.trim().is_empty() => one,
            _ => return Err(NO_BOX),
        },
    };
    if text.encode_utf16().count() > MAX_MESSAGE {
        return Err(TOO_LONG);
    }
    Ok((chat, text.clone()))
}

fn draft(chat: Option<&str>, text: &str) -> Gate {
    let to = chat.unwrap_or("the open chat");
    Gate::Card {
        label: format!("Write a WhatsApp draft to {to}"),
        details: format!("Type in the WhatsApp chat with {to}, not sent:\n{text}"),
    }
}

/// A browser page whose address cannot be read may be WhatsApp: a send
/// refuses there, any other step passes.
pub fn gate_unknown(f: &Frame, a: &Action) -> Gate {
    // A page that shows a chat header is treated as WhatsApp; any other page
    // refuses only an Enter and a click on a control labelled Send.
    let send = if open_chat(f).is_some() {
        sends(f, a)
    } else {
        match &a.gesture {
            Gesture::Enter | Gesture::Type { submit: true, .. } => true,
            Gesture::Shortcut { key } => key == "enter",
            Gesture::Click | Gesture::Double => SEND.is_match(&a.target.label),
            _ => false,
        }
    };
    if send {
        Gate::Refuse(NO_ADDRESS)
    } else {
        Gate::Pass
    }
}

/// A link that opens a WhatsApp chat with a message filled in is a draft.
pub fn url_gate(p: &Permissions, url: &str) -> Gate {
    let Some((to, text)) = prefilled(url) else {
        return Gate::Pass;
    };
    if !p.patient_text {
        return Gate::Refuse(NO_PATIENT_TEXT);
    }
    if !p.whatsapp.draft {
        return Gate::Refuse(NO_PREFILL);
    }
    Gate::Card {
        label: format!("Open a WhatsApp draft to {to}"),
        details: format!("Type in the WhatsApp chat with {to}, not sent:\n{text}"),
    }
}

/// The chat and the text of a prefilled link: `text=` on wa.me or a
/// whatsapp.com page, or any `whatsapp://send`.
fn prefilled(url: &str) -> Option<(String, String)> {
    let u = reqwest::Url::parse(url).ok()?;
    let param = |name: &str| {
        u.query_pairs()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.into_owned())
    };
    let host = u.host_str().unwrap_or_default().to_ascii_lowercase();
    let web = matches!(u.scheme(), "http" | "https")
        && ["wa.me", "whatsapp.com"]
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")));
    let text = match u.scheme() {
        "whatsapp" if host == "send" => param("text").unwrap_or_default(),
        _ if web => param("text")?,
        _ => return None,
    };
    let path = u.path().trim_matches('/');
    let to = param("phone")
        .or_else(|| (host == "wa.me" && !path.is_empty()).then(|| path.to_string()))
        .unwrap_or_else(|| "a WhatsApp chat".into());
    Some((to, text))
}

/// Put a WhatsApp card's label and details on `card`; the collapsed view
/// points to the details, which hold the whole message. A card that would
/// show the chat or message masked refuses (`MASKED`): approval must see
/// exactly what goes into the chat.
pub fn dress(
    card: &mut Review,
    (label, details): (String, String),
    r: &Redactor,
) -> Result<(), &'static str> {
    let (shown_label, shown_details) = (r.display(&label), r.display(&details));
    if shown_label != label || shown_details != details {
        return Err(MASKED);
    }
    card.context = format!("{label}. Open Details for the whole message.");
    card.label = label;
    card.details = details;
    Ok(())
}

/// The open chat's name: the one text on the chat header's row, the topmost
/// row above the message list in the message box's column, inside the page
/// (never browser chrome) and not a WhatsApp banner. `None` when there is no
/// page area in a browser, no such row, or more than one name on it.
pub fn open_chat(f: &Frame) -> Option<String> {
    static NOT_NAMES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:whatsapp|profile|click here|contact info|online|typing|last seen|search|menu|video call|voice call|more options|get the app|not connected|get notified|notifications?|turn on|keep your phone|update|end-to-end|encrypted)\b",
        )
        .unwrap()
    });
    let message_box = message_box(f)?.rect;
    let area = match f.document {
        Some(page) => page,
        None if !crate::navigation::is_browser(&f.window.app) => f.window.bounds,
        None => return None,
    };
    let column = (message_box.x - 120.)..(message_box.x + message_box.w);
    let top = area.y + area.h / 5.;
    let names: Vec<(&str, Rect)> = f
        .spans
        .iter()
        .map(|s| (s.text.trim(), s.rect))
        .chain(
            f.targets
                .iter()
                .filter(|t| !t.editable)
                .map(|t| (t.label.trim(), t.rect)),
        )
        .filter(|(text, r)| {
            column.contains(&r.x)
                && r.y >= area.y
                && r.y + r.h <= top
                && text.chars().any(char::is_alphanumeric)
                && !NOT_NAMES.is_match(text)
        })
        .collect();
    let first = names.iter().map(|(_, r)| r.y).min_by(f64::total_cmp)?;
    let mut row: Vec<&str> = names
        .iter()
        .filter(|(_, r)| (r.y - first).abs() <= 6.)
        .map(|(text, _)| *text)
        .collect();
    row.sort_unstable();
    row.dedup();
    match row[..] {
        [one] => Some(one.to_string()),
        _ => None,
    }
}
