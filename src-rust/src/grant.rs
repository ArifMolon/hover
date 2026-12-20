//! Mode C (`send_list`): one card approves a list of WhatsApp follow-ups
//! (chat name, message) for one run. A send then passes the review only when
//! the open chat equals the current item's chat and the message equals its
//! text exactly; anything else skips the item. Sends are counted per local
//! day in the data folder, so the daily cap holds across restarts.
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    ops::RangeInclusive,
    path::{Path, PathBuf},
    time::Duration,
};

pub const NO_LIST: &str =
    "This clinic does not allow WhatsApp follow-up lists, so I did not send anything.";
pub const NO_MCP: &str =
    "A connected client cannot send WhatsApp follow-up lists; ask in the chat or by voice.";
pub const LIST_SHOWN: &str = "List card shown; approve it to start.";
pub const LIST_BUSY: &str =
    "A follow-up list is already running; stop it or let it finish before starting another.";
pub const NOT_WIRED: &str =
    "This build cannot start a follow-up list on its own yet, so I did not send anything.";
pub const LIST_CHANGED: &str =
    "The control mode or this clinic's settings changed during the follow-up list, so I stopped it.";
pub const NO_DAY: &str = "I could not read today's local date, so I did not send anything.";
pub const EMPTY: &str = "The follow-up list is empty, so I did not send anything.";
pub const BLANK: &str =
    "A follow-up in the list has no chat name or no message, so I did not send anything.";
pub const ONE_LINE: &str =
    "A follow-up in the list has a line break, which may send half of it, so I did not send anything.";
pub const TOO_LONG: &str =
    "A follow-up in the list is longer than I can check before sending, so I did not send anything.";
pub const SAME_CHAT: &str =
    "Two follow-ups in the list go to the same chat name, and I cannot tell those chats apart, so I did not send anything.";
pub const OVER_CAP: &str =
    "The follow-up list is longer than what is left of today's WhatsApp quota, so I did not send anything.";
pub const CAP_REACHED: &str = "Today's WhatsApp quota is used up, so I did not send anything more.";
pub const NO_COUNT: &str =
    "I could not read today's WhatsApp send count, so I did not send anything.";
pub const SKIPPED: &str =
    "The open chat or the message did not match the approved follow-up, so I skipped it.";

/// Gaps between two sends, so the number is not flagged for bulk messaging.
pub const HUMAN_GAP: RangeInclusive<Duration> = Duration::from_secs(20)..=Duration::from_secs(90);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub chat: String,
    pub text: String,
}

/// An approved list. It lives in one run and dies with it.
#[derive(Debug)]
pub struct ListGrant {
    items: Vec<Item>,
    /// The item being sent now.
    current: Option<usize>,
    /// The covered item whose input is on its way, until it is dispatched.
    pending: Option<usize>,
    sent: Vec<bool>,
}

/// Check a list for its one card: not empty, no blank or repeated chat, no
/// message a send could not check whole, and no longer than what is left of
/// today's `cap`.
pub fn approve_list(
    items: Vec<Item>,
    cap: u32,
    sent_today: u32,
) -> Result<ListGrant, &'static str> {
    if items.is_empty() {
        return Err(EMPTY);
    }
    if items
        .iter()
        .any(|i| i.chat.trim().is_empty() || i.text.trim().is_empty())
    {
        return Err(BLANK);
    }
    if items.iter().any(|i| i.text.contains(['\n', '\r'])) {
        return Err(ONE_LINE);
    }
    if items
        .iter()
        .any(|i| i.text.encode_utf16().count() > crate::whatsapp::MAX_MESSAGE)
    {
        return Err(TOO_LONG);
    }
    if items
        .iter()
        .enumerate()
        .any(|(n, i)| items[..n].iter().any(|o| o.chat == i.chat))
    {
        return Err(SAME_CHAT);
    }
    let left = cap.saturating_sub(sent_today);
    if left == 0 {
        return Err(CAP_REACHED);
    }
    if items.len() > left as usize {
        return Err(OVER_CAP);
    }
    Ok(ListGrant {
        sent: vec![false; items.len()],
        items,
        current: None,
        pending: None,
    })
}

impl ListGrant {
    /// The card's label and details: every chat with its whole message.
    pub fn card(&self) -> (String, String) {
        let n = self.items.len();
        let label = if n == 1 {
            "Send 1 WhatsApp follow-up".to_string()
        } else {
            format!("Send {n} WhatsApp follow-ups, one by one")
        };
        let list: Vec<String> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| format!("{}. {}:\n{}", i + 1, item.chat, item.text))
            .collect();
        let details = format!(
            "Send in each patient's own WhatsApp chat, with a pause between sends. A chat or message that does not match is skipped:\n\n{}",
            list.join("\n\n")
        );
        (label, details)
    }
    /// Work on item `i` from now on.
    pub fn start(&mut self, i: usize) {
        self.current = Some(i);
        self.pending = None;
    }
    /// The current item, when it is neither sent nor on its way and the open
    /// chat and the message equal its chat and text exactly.
    pub fn covers(&self, chat_on_screen: &str, text: &str) -> Option<usize> {
        let i = self.current?;
        let item = &self.items[i];
        (!self.sent[i]
            && self.pending != Some(i)
            && item.chat == chat_on_screen
            && item.text == text)
            .then_some(i)
    }
    /// Item `i` passed the check; it is sent once its input is dispatched.
    pub fn hold(&mut self, i: usize) {
        self.pending = Some(i);
    }
    /// The input of the held item was dispatched.
    pub fn dispatched(&mut self) {
        if let Some(i) = self.pending.take() {
            self.sent[i] = true;
        }
    }
    /// Whether item `i` passed the check but was never dispatched.
    pub fn held(&self, i: usize) -> bool {
        self.pending == Some(i)
    }
    pub fn was_sent(&self, i: usize) -> bool {
        self.sent[i]
    }
}

/// A random gap in `range`.
pub fn gap(range: &RangeInclusive<Duration>) -> Duration {
    let span = range.end().saturating_sub(*range.start()).as_millis();
    let pick = uuid::Uuid::new_v4().as_u128() % (span + 1);
    *range.start() + Duration::from_millis(pick as u64)
}

/// Sends per local day, kept in the data folder.
pub struct Counter(PathBuf);

const COUNTER: &str = "whatsapp-sends.json";

#[derive(Serialize, Deserialize)]
struct Day {
    day: String,
    sent: u32,
}

impl Counter {
    pub fn in_dir(dir: &Path) -> Self {
        Self(dir.join(COUNTER))
    }
    /// Today's sends, on the local day.
    pub fn today(&self) -> Result<u32> {
        self.sent_on(&local_day()?)
    }
    /// Count one more send today; the new total.
    pub fn add(&self) -> Result<u32> {
        self.add_on(&local_day()?)
    }
    /// Sends on `day`. No file, or another day's, is 0; a file that cannot
    /// be read is an error, never 0.
    pub fn sent_on(&self, day: &str) -> Result<u32> {
        let raw = match std::fs::read_to_string(&self.0) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            other => other.context(NO_COUNT)?,
        };
        let saved: Day = serde_json::from_str(&raw).context(NO_COUNT)?;
        Ok(if saved.day == day { saved.sent } else { 0 })
    }
    /// Count one more send on `day`; the new total.
    pub fn add_on(&self, day: &str) -> Result<u32> {
        let sent = self.sent_on(day)? + 1;
        let dir = self.0.parent().context(NO_COUNT)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(
            &mut file,
            &Day {
                day: day.into(),
                sent,
            },
        )?;
        file.persist(&self.0)?;
        Ok(sent)
    }
}

/// Today's local date (YYYY-MM-DD). On Unix it comes from the C library's
/// `localtime_r`, which is safe with threads; `time`'s `now_local` refuses
/// once a process has threads. A date that cannot be read is an error, never
/// UTC.
#[cfg(unix)]
pub fn local_day() -> Result<String> {
    use std::os::raw::{c_char, c_int, c_long};
    // `struct tm` on macOS and glibc.
    #[repr(C)]
    struct Tm {
        sec: c_int,
        min: c_int,
        hour: c_int,
        mday: c_int,
        mon: c_int,
        year: c_int,
        wday: c_int,
        yday: c_int,
        isdst: c_int,
        gmtoff: c_long,
        zone: *const c_char,
    }
    extern "C" {
        fn localtime_r(time: *const c_long, out: *mut Tm) -> *mut Tm;
    }
    let now = c_long::try_from(time::OffsetDateTime::now_utc().unix_timestamp()).context(NO_DAY)?;
    let mut tm = std::mem::MaybeUninit::<Tm>::zeroed();
    // SAFETY: `localtime_r` reads `now` and writes only into `tm`; both live
    // across the call. A null return means it failed and `tm` is not read.
    let read = unsafe { localtime_r(&now, tm.as_mut_ptr()) };
    anyhow::ensure!(!read.is_null(), NO_DAY);
    // SAFETY: zeroed, then filled by a successful `localtime_r`.
    let tm = unsafe { tm.assume_init() };
    Ok(format!(
        "{:04}-{:02}-{:02}",
        tm.year + 1900,
        tm.mon + 1,
        tm.mday
    ))
}
/// Today's local date (YYYY-MM-DD); Windows reads the offset safely.
#[cfg(not(unix))]
pub fn local_day() -> Result<String> {
    let offset = time::UtcOffset::current_local_offset().context(NO_DAY)?;
    Ok(time::OffsetDateTime::now_utc()
        .to_offset(offset)
        .date()
        .to_string())
}
