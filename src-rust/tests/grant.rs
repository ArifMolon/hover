//! Mode C: one card approves a WhatsApp follow-up list, each send passes the
//! review only in the item's own chat with the item's exact text, anything
//! else skips the item, the daily cap holds across restarts and a stop
//! cancels the rest.
use anyhow::Result;
use async_trait::async_trait;
use reflexdesk::{
    engine::*,
    grant::{
        Counter, Item, CAP_REACHED, LIST_BUSY, LIST_CHANGED, LIST_SHOWN, NO_LIST, NO_MCP, ONE_LINE,
        OVER_CAP, SAME_CHAT, TOO_LONG,
    },
    guard::Interlock,
    model::*,
    platform::{BrowserPage, DesktopDriver},
    providers::AgentMove,
    settings::{Keys, Prefs},
    tenant::TenantSettings,
    whatsapp::MASKED,
};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc, Mutex,
    },
};
use tokio::time::{sleep, Duration};

const AYSE: &str = "Ayşe Yılmaz";
const MEHMET: &str = "Mehmet Kaya";
const ZEYNEP: &str = "Zeynep Demir";
const STRANGER: &str = "Ali Veli";

fn text(chat: &str) -> String {
    format!("Merhaba {chat}, kontrol randevunuz için sizi arayalım mı?")
}
fn item(chat: &str) -> Item {
    Item {
        chat: chat.into(),
        text: text(chat),
    }
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x, y, w, h }
}

/// The WhatsApp desktop app. For item n the planner finds `chats[n]` open:
/// a search field (el_001), the message box (el_002) and Send (el_003).
struct Screen {
    chats: Vec<&'static str>,
    /// The item the planner works on, from 1; 0 before the first.
    item: AtomicUsize,
    /// Items the planner finished.
    done: AtomicUsize,
    /// The item (from 1) that finds Notes in front instead of WhatsApp.
    notes_at: Option<usize>,
    /// The item (from 1) whose input the window refuses.
    refuses_at: Option<usize>,
    sent: Mutex<Vec<Gesture>>,
}
impl Screen {
    fn new(chats: &[&'static str]) -> Self {
        Self {
            chats: chats.to_vec(),
            item: AtomicUsize::new(0),
            done: AtomicUsize::new(0),
            notes_at: None,
            refuses_at: None,
            sent: Mutex::default(),
        }
    }
    fn window(&self) -> WindowInfo {
        let app = if self.notes_at == Some(self.item.load(SeqCst)) {
            "Notes"
        } else {
            "WhatsApp"
        };
        WindowInfo {
            id: 6,
            pid: 17,
            app: app.into(),
            title: app.into(),
            bounds: rect(0., 0., 1000., 700.),
        }
    }
    fn frame(&self) -> Frame {
        let target = |label: &str, role: &str, r: Rect, editable: bool| Target {
            label: label.into(),
            role: role.into(),
            rect: r,
            editable,
            ..Default::default()
        };
        let mut spans = vec![Span {
            text: "Chats".into(),
            rect: rect(20., 100., 80., 20.),
        }];
        let n = self.item.load(SeqCst);
        if let Some(chat) = n.checked_sub(1).and_then(|i| self.chats.get(i)) {
            spans.push(Span {
                text: (*chat).into(),
                rect: rect(420., 100., 180., 20.),
            });
        }
        // A sent message shows in the message list.
        if let Some(last) = self.sent().last() {
            spans.push(Span {
                text: last.clone(),
                rect: rect(430., 400., 400., 20.),
            });
        }
        Frame {
            window: self.window(),
            source: "fixture".into(),
            targets: vec![
                target("Search", "AXTextField", rect(10., 140., 300., 30.), true),
                target(
                    "Type a message",
                    "AXTextArea",
                    rect(440., 650., 480., 30.),
                    true,
                ),
                target("Send", "AXButton", rect(940., 650., 40., 30.), false),
            ],
            spans,
            ..Default::default()
        }
    }
    /// The messages sent with Enter, in order.
    fn sent(&self) -> Vec<String> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter_map(|g| match g {
                Gesture::Type { text, submit: true } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }
}
impl DesktopDriver for Screen {
    fn supports(&self) -> reflexdesk::platform::Capabilities {
        reflexdesk::platform::Capabilities::everything()
    }
    fn permissions(&self) -> Permissions {
        Permissions {
            capture: true,
            accessibility: true,
            monitor: true,
            monitor_allowed: true,
            microphone: false,
        }
    }
    fn permissions_page(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn monitor(&self, _: Arc<Interlock>) -> Result<()> {
        Ok(())
    }
    fn observe(&self, _: bool) -> Result<Frame> {
        Ok(self.frame())
    }
    fn browser_page(&self, _: bool) -> Result<Option<BrowserPage>> {
        Ok(None)
    }
    fn dispatch(&self, _: &WindowInfo, a: &Action, l: &Interlock, t: u64) -> Result<()> {
        anyhow::ensure!(l.live(t), "Stopped");
        anyhow::ensure!(
            self.refuses_at != Some(self.item.load(SeqCst)),
            "The window refused the input"
        );
        self.sent.lock().unwrap().push(a.gesture.clone());
        Ok(())
    }
}

/// The planner, per item: it opens the item's chat (the screen shows
/// `Screen.chats[n]`), types `texts[n]` with Enter, then finishes.
struct Hands {
    screen: Arc<Screen>,
    texts: Vec<String>,
}
#[async_trait]
impl Brain for Hands {
    async fn route(
        &self,
        _: &Session<'_>,
        _: &str,
        _: &reflexdesk::workflow::PlanningContext,
    ) -> Result<(Lane, bool)> {
        unreachable!("a list is never routed")
    }
    async fn next_move(
        &self,
        _: &Session<'_>,
        _: &str,
        history: &[String],
        _: Option<&Frame>,
        _: &reflexdesk::workflow::PlanningContext,
    ) -> Result<AgentMove> {
        Ok(match history.last() {
            None => {
                self.screen.item.fetch_add(1, SeqCst);
                AgentMove::Wait {
                    ms: 0,
                    reason: "Opening the chat".into(),
                }
            }
            Some(last) if last.starts_with("Waited") => {
                let n = self.screen.item.load(SeqCst);
                AgentMove::Type {
                    goal: "Type the message".into(),
                    target: Some("el_002".into()),
                    text: self.texts[n - 1].clone(),
                    submit: true,
                    reason: String::new(),
                }
            }
            Some(_) => {
                self.screen.done.fetch_add(1, SeqCst);
                AgentMove::Done {
                    answer: "Sent".into(),
                }
            }
        })
    }
    async fn plan(
        &self,
        _: &Session<'_>,
        _: &str,
        _: &Frame,
        _: &reflexdesk::workflow::PlanningContext,
    ) -> Result<Vec<Step>> {
        unreachable!()
    }
    async fn choose(
        &self,
        _: &Session<'_>,
        _: &Frame,
        _: &Step,
        _: Option<&str>,
        _: bool,
    ) -> Result<Pick> {
        Ok(Pick {
            choice: "press_enter".into(),
            confidence: 0.97,
            external: 0.,
            injection: 0.,
            previous: 1.,
            clarity: 2.,
            usage: Usage::default(),
            model: "decision".into(),
        })
    }
}

struct Lab {
    rt: Arc<Runtime>,
    screen: Arc<Screen>,
    cards: Arc<AtomicUsize>,
    /// Every event the run sent the interface, as JSON.
    events: Arc<Mutex<Vec<String>>>,
}
fn mode_c(cap: u32) -> TenantSettings {
    let mut t = TenantSettings::safe("myra-dental");
    t.permissions.patient_text = true;
    t.permissions.whatsapp.send_list = true;
    t.permissions.whatsapp.daily_cap = cap;
    t
}
/// A runtime on data folder `dir`: the screen shows `chats` in turn and the
/// planner types `texts` in turn.
fn open(dir: &Path, tenant: TenantSettings, chats: &[&'static str], texts: Vec<String>) -> Lab {
    open_on(dir, tenant, Screen::new(chats), texts)
}
fn open_on(dir: &Path, tenant: TenantSettings, screen: Screen, texts: Vec<String>) -> Lab {
    // Never start the MCP servers this computer lists.
    reflexdesk::sources::use_none();
    let screen = Arc::new(screen);
    let cards = Arc::new(AtomicUsize::new(0));
    let seen = cards.clone();
    let events = Arc::new(Mutex::new(Vec::new()));
    let heard = events.clone();
    let rt = Runtime::new(
        dir.into(),
        screen.clone(),
        Keys::default(),
        Prefs {
            screen: true,
            ..Prefs::default()
        },
        Arc::new(Hands {
            screen: screen.clone(),
            texts,
        }),
        Arc::new(move |name, value| {
            if name == "review" {
                seen.fetch_add(1, SeqCst);
            }
            heard.lock().unwrap().push(format!("{name} {value}"));
        }),
    )
    .unwrap();
    *rt.mode.lock().unwrap() = Mode::Drive;
    rt.set_tenant(Some(Arc::new(tenant)));
    *rt.send_gap.lock().unwrap() = Duration::ZERO..=Duration::ZERO;
    Lab {
        rt: rt.shared(),
        screen,
        cards,
        events,
    }
}
/// Each item's chat is open and the planner types each item's text.
fn faithful(dir: &Path, tenant: TenantSettings, items: &[Item]) -> Lab {
    let chats: Vec<&'static str> = items
        .iter()
        .map(|i| &*Box::leak(i.chat.clone().into_boxed_str()))
        .collect();
    open(
        dir,
        tenant,
        &chats,
        items.iter().map(|i| i.text.clone()).collect(),
    )
}

impl Lab {
    fn start(&self, items: Vec<Item>) -> tokio::task::JoinHandle<Result<serde_json::Value>> {
        let rt = self.rt.clone();
        tokio::spawn(async move {
            rt.send_list(uuid::Uuid::new_v4().to_string(), items, Origin::Local)
                .await
        })
    }
    /// The list's card; nothing is sent before it is answered.
    async fn card(&self, job: &tokio::task::JoinHandle<Result<serde_json::Value>>) -> Review {
        for _ in 0..400 {
            if let Some(card) = self.rt.card() {
                assert!(self.screen.sent().is_empty());
                return card;
            }
            assert!(!job.is_finished(), "the run ended without a card");
            sleep(Duration::from_millis(5)).await;
        }
        panic!("no card")
    }
    /// Approve the list's one card and wait for the run.
    async fn approve(&self, items: Vec<Item>) -> Result<serde_json::Value> {
        let job = self.start(items);
        let card = self.card(&job).await;
        self.rt.respond(&card.nonce, true).unwrap();
        tokio::time::timeout(Duration::from_secs(20), job)
            .await
            .expect("the run ends")
            .unwrap()
    }
    /// The sentence a list is refused with, before any card or input.
    async fn refusal(&self, items: Vec<Item>) -> String {
        let end = tokio::time::timeout(Duration::from_secs(5), self.start(items))
            .await
            .expect("the run ends")
            .unwrap();
        assert_eq!(self.cards.load(SeqCst), 0, "no card");
        assert!(self.screen.sent().is_empty());
        end.expect_err("a refusal").to_string()
    }
}

#[tokio::test]
async fn one_approval_covers_matching_items() {
    let dir = tempfile::tempdir().unwrap();
    let items = vec![item(AYSE), item(MEHMET), item(ZEYNEP)];
    let lab = faithful(dir.path(), mode_c(15), &items);
    let job = lab.start(items.clone());
    let card = lab.card(&job).await;
    // The one card lists every chat with its whole message.
    for i in &items {
        assert!(card.details.contains(&format!("{}:\n{}", i.chat, i.text)));
    }
    assert!(card.label.contains('3'), "{}", card.label);
    lab.rt.respond(&card.nonce, true).unwrap();
    let out = tokio::time::timeout(Duration::from_secs(20), job)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        lab.screen.sent(),
        items.iter().map(|i| i.text.clone()).collect::<Vec<_>>()
    );
    assert_eq!(lab.cards.load(SeqCst), 1, "one card for the whole list");
    assert_eq!(out["sent"], 3);
}

#[tokio::test]
async fn mismatched_chat_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let items = vec![item(AYSE), item(MEHMET), item(ZEYNEP)];
    // Mehmet's turn finds a stranger's chat open.
    let lab = open(
        dir.path(),
        mode_c(15),
        &[AYSE, STRANGER, ZEYNEP],
        items.iter().map(|i| i.text.clone()).collect(),
    );
    let out = lab.approve(items).await.unwrap();
    assert_eq!(lab.screen.sent(), vec![text(AYSE), text(ZEYNEP)]);
    assert_eq!(lab.cards.load(SeqCst), 1, "a skip shows no card");
    assert_eq!(out["sent"], 2);
    assert_eq!(out["skipped"], 1);

    // A prefix or another case of the name is another chat.
    for shown in ["Ayşe", "ayşe yılmaz"] {
        let dir = tempfile::tempdir().unwrap();
        let lab = open(dir.path(), mode_c(15), &[shown], vec![text(AYSE)]);
        let out = lab.approve(vec![item(AYSE)]).await.unwrap();
        assert!(lab.screen.sent().is_empty(), "{shown}");
        assert_eq!(out["skipped"], 1);
    }

    // No readable chat name skips the item too.
    let dir = tempfile::tempdir().unwrap();
    let lab = open(
        dir.path(),
        mode_c(15),
        &[AYSE],
        vec![text(AYSE), text(MEHMET)],
    );
    let out = lab.approve(vec![item(AYSE), item(MEHMET)]).await.unwrap();
    assert_eq!(lab.screen.sent(), vec![text(AYSE)]);
    assert_eq!(out["skipped"], 1);
}

#[tokio::test]
async fn edited_text_not_covered() {
    let dir = tempfile::tempdir().unwrap();
    let items = vec![item(AYSE), item(MEHMET)];
    let lab = open(
        dir.path(),
        mode_c(15),
        &[AYSE, MEHMET],
        vec![text(AYSE), format!("{} ", text(MEHMET))],
    );
    let out = lab.approve(items).await.unwrap();
    assert_eq!(lab.screen.sent(), vec![text(AYSE)]);
    assert_eq!(lab.cards.load(SeqCst), 1, "an edited text shows no card");
    assert_eq!(out["sent"], 1);
    assert_eq!(out["skipped"], 1);
}

#[tokio::test]
async fn cap_stops_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    {
        let items = vec![item(AYSE), item(MEHMET)];
        let lab = faithful(dir.path(), mode_c(3), &items);
        assert_eq!(lab.approve(items).await.unwrap()["sent"], 2);
    }
    // A restart: a new runtime on the same data folder.
    let items = vec![item(ZEYNEP), item(STRANGER)];
    let lab = faithful(dir.path(), mode_c(3), &items);
    assert_eq!(lab.refusal(items).await, OVER_CAP);
    let lab = faithful(dir.path(), mode_c(3), &[item(ZEYNEP)]);
    assert_eq!(lab.approve(vec![item(ZEYNEP)]).await.unwrap()["sent"], 1);
    let lab = faithful(dir.path(), mode_c(3), &[item(STRANGER)]);
    assert_eq!(lab.refusal(vec![item(STRANGER)]).await, CAP_REACHED);

    // A counter that cannot be read refuses, it never starts again at 0.
    std::fs::write(dir.path().join("whatsapp-sends.json"), "{").unwrap();
    let lab = faithful(dir.path(), mode_c(3), &[item(STRANGER)]);
    assert!(lab.refusal(vec![item(STRANGER)]).await.contains("count"));
}

impl Lab {
    /// Start a list the way the voice tool does: its own run, back at once.
    async fn start_detached(&self, items: Vec<Item>) -> Result<serde_json::Value> {
        tokio::time::timeout(Duration::from_secs(5), self.rt.start_list(items))
            .await
            .expect("the call returns at once")
    }
    async fn wait_until(&self, done: impl Fn() -> bool) {
        for _ in 0..2000 {
            if done() {
                return;
            }
            sleep(Duration::from_millis(5)).await;
        }
        panic!("timed out")
    }
}

#[tokio::test]
async fn voice_list_returns_before_the_card_is_answered() {
    let dir = tempfile::tempdir().unwrap();
    let items = vec![item(AYSE), item(MEHMET)];
    let lab = faithful(dir.path(), mode_c(15), &items);
    let out = lab.start_detached(items.clone()).await.unwrap();
    assert_eq!(out["message"], LIST_SHOWN);
    // The call approved nothing: the list's card waits, nothing is sent.
    let card = lab.rt.card().expect("the list card");
    assert!(card.details.contains(&items[1].text));
    assert!(lab.screen.sent().is_empty());
    lab.rt.respond(&card.nonce, true).unwrap();
    lab.wait_until(|| lab.screen.sent().len() == 2).await;
    assert_eq!(lab.screen.sent(), vec![text(AYSE), text(MEHMET)]);
    assert_eq!(lab.cards.load(SeqCst), 1);
    // A refusal still comes back from the call itself.
    lab.wait_until(|| lab.rt.lock.state() == "idle").await;
    let over = vec![item(ZEYNEP); 1];
    let mut off = mode_c(15);
    off.permissions.whatsapp.send_list = false;
    lab.rt.set_tenant(Some(Arc::new(off)));
    assert_eq!(
        lab.start_detached(over).await.unwrap_err().to_string(),
        NO_LIST
    );
}

#[tokio::test]
async fn stop_cancels_rest() {
    let dir = tempfile::tempdir().unwrap();
    let items = vec![item(AYSE), item(MEHMET), item(ZEYNEP)];
    let lab = faithful(dir.path(), mode_c(15), &items);
    *lab.rt.send_gap.lock().unwrap() = Duration::from_secs(30)..=Duration::from_secs(30);
    lab.start_detached(items.clone()).await.unwrap();
    let card = lab.rt.card().unwrap();
    lab.rt.respond(&card.nonce, true).unwrap();
    // Item 1 is done: the run is in its 30 s gap.
    lab.wait_until(|| lab.screen.done.load(SeqCst) == 1).await;
    sleep(Duration::from_millis(200)).await;
    assert_eq!(lab.screen.item.load(SeqCst), 1, "item 2 waits for the gap");
    assert_eq!(lab.screen.sent(), vec![text(AYSE)]);
    lab.rt.stop();
    // The run ends at once and frees the desktop.
    tokio::time::timeout(Duration::from_secs(5), async {
        while lab.rt.lock.state() != "idle" {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("a stop ends the run at once");
    sleep(Duration::from_millis(300)).await;
    assert_eq!(lab.screen.sent(), vec![text(AYSE)]);
    // A new list may start after the stop.
    assert_eq!(
        lab.start_detached(vec![item(STRANGER)]).await.unwrap()["message"],
        LIST_SHOWN
    );
    lab.rt.stop();
}

/// Wait until the desktop is free again.
async fn idle(lab: &Lab) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while lab.rt.lock.state() != "idle" {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the run ends");
}

#[tokio::test]
async fn stop_or_decline_at_the_list_card_sends_and_counts_nothing() {
    for decline in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let items = vec![item(AYSE), item(MEHMET)];
        let lab = faithful(dir.path(), mode_c(15), &items);
        lab.start_detached(items).await.unwrap();
        let card = lab.rt.card().unwrap();
        if decline {
            lab.rt.respond(&card.nonce, false).unwrap();
        } else {
            lab.rt.stop();
        }
        idle(&lab).await;
        sleep(Duration::from_millis(300)).await;
        assert!(lab.screen.sent().is_empty(), "decline {decline}");
        assert_eq!(Counter::in_dir(dir.path()).today().unwrap(), 0);
    }
}

#[tokio::test]
async fn a_risky_send_shows_its_own_card() {
    let dir = tempfile::tempdir().unwrap();
    // The guard asks about a payment: not the plain send the list approved.
    let risky = Item {
        chat: MEHMET.into(),
        text: "Merhaba Mehmet Bey, payment link ektedir.".into(),
    };
    let items = vec![item(AYSE), risky.clone()];
    let lab = faithful(dir.path(), mode_c(15), &items);
    let job = lab.start(items);
    let list = lab.card(&job).await;
    lab.rt.respond(&list.nonce, true).unwrap();
    lab.wait_until(|| lab.rt.card().is_some_and(|c| c.nonce != list.nonce))
        .await;
    let own = lab.rt.card().unwrap();
    assert!(own.details.contains(&risky.text), "{}", own.details);
    assert_eq!(
        lab.screen.sent(),
        vec![text(AYSE)],
        "nothing before the card"
    );
    lab.rt.respond(&own.nonce, true).unwrap();
    let out = tokio::time::timeout(Duration::from_secs(20), job)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(lab.screen.sent(), vec![text(AYSE), risky.text]);
    assert_eq!(out["sent"], 2);
    assert_eq!(lab.cards.load(SeqCst), 2);
}

#[tokio::test]
async fn a_changed_mode_or_setting_stops_before_the_gap() {
    for change in ["mode", "settings"] {
        let dir = tempfile::tempdir().unwrap();
        let items = vec![item(AYSE), item(MEHMET)];
        let lab = faithful(dir.path(), mode_c(15), &items);
        *lab.rt.send_gap.lock().unwrap() = Duration::from_secs(30)..=Duration::from_secs(30);
        let job = lab.start(items);
        let card = lab.card(&job).await;
        lab.rt.respond(&card.nonce, true).unwrap();
        lab.wait_until(|| !lab.screen.sent().is_empty()).await;
        if change == "mode" {
            *lab.rt.mode.lock().unwrap() = Mode::DryRun;
        } else {
            let mut t = mode_c(15);
            t.permissions.whatsapp.daily_cap = 10;
            lab.rt.set_tenant(Some(Arc::new(t)));
        }
        let end = tokio::time::timeout(Duration::from_secs(10), job)
            .await
            .expect("stopped at once, not after the 30 s gap")
            .unwrap();
        let why = end.unwrap_err().to_string();
        assert!(
            why == LIST_CHANGED || why == "Mode changed",
            "{change}: {why}"
        );
        assert_eq!(lab.screen.sent(), vec![text(AYSE)]);
    }
}

#[tokio::test]
async fn the_right_text_in_another_app_is_not_covered() {
    let dir = tempfile::tempdir().unwrap();
    let items = vec![item(AYSE), item(MEHMET)];
    let mut screen = Screen::new(&[AYSE, MEHMET]);
    // Mehmet's turn finds Notes in front.
    screen.notes_at = Some(2);
    let lab = open_on(
        dir.path(),
        mode_c(15),
        screen,
        items.iter().map(|i| i.text.clone()).collect(),
    );
    let job = lab.start(items);
    let list = lab.card(&job).await;
    lab.rt.respond(&list.nonce, true).unwrap();
    // The step gets the normal review, not the list's approval.
    lab.wait_until(|| lab.rt.card().is_some_and(|c| c.nonce != list.nonce))
        .await;
    assert_eq!(lab.screen.sent(), vec![text(AYSE)]);
    let other = lab.rt.card().unwrap();
    lab.rt.respond(&other.nonce, false).unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(10), job).await;
    assert_eq!(lab.screen.sent(), vec![text(AYSE)]);
    assert_eq!(Counter::in_dir(dir.path()).today().unwrap(), 1);
}

#[tokio::test]
async fn a_replayed_send_is_refused() {
    // The grant itself: an item covers one send.
    let mut grant = reflexdesk::grant::approve_list(vec![item(AYSE)], 15, 0).unwrap();
    grant.start(0);
    assert_eq!(grant.covers(AYSE, &text(AYSE)), Some(0));
    grant.hold(0);
    assert_eq!(grant.covers(AYSE, &text(AYSE)), None, "on its way");
    grant.dispatched();
    assert!(grant.was_sent(0));
    assert_eq!(grant.covers(AYSE, &text(AYSE)), None, "sent");
    // In a run: Mehmet's turn sends Ayşe's message in Ayşe's chat again.
    let dir = tempfile::tempdir().unwrap();
    let lab = open(
        dir.path(),
        mode_c(15),
        &[AYSE, AYSE],
        vec![text(AYSE), text(AYSE)],
    );
    let out = lab.approve(vec![item(AYSE), item(MEHMET)]).await.unwrap();
    assert_eq!(lab.screen.sent(), vec![text(AYSE)]);
    assert_eq!(out["skipped"], 1);
    assert_eq!(Counter::in_dir(dir.path()).today().unwrap(), 1);
}

#[cfg(unix)]
#[test]
fn the_counter_keeps_the_local_day() {
    // The local date, as the system's own `date` reads it.
    let system = std::process::Command::new("date")
        .arg("+%F")
        .output()
        .unwrap();
    let system = String::from_utf8(system.stdout).unwrap();
    // Read from a test thread: a process with threads still gets it.
    assert_eq!(reflexdesk::grant::local_day().unwrap(), system.trim());
    let dir = tempfile::tempdir().unwrap();
    let counter = Counter::in_dir(dir.path());
    counter.add_on("2026-12-20").unwrap();
    counter.add_on("2026-12-20").unwrap();
    assert_eq!(counter.sent_on("2026-12-20").unwrap(), 2);
    // A new local day starts at 0.
    assert_eq!(counter.sent_on("2026-12-21").unwrap(), 0);
    assert_eq!(counter.add_on("2026-12-21").unwrap(), 1);
    assert_eq!(counter.sent_on("2026-12-20").unwrap(), 0);
}

#[tokio::test]
async fn second_list_while_one_runs_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let items = vec![item(AYSE), item(MEHMET)];
    let lab = faithful(dir.path(), mode_c(15), &items);
    lab.start_detached(items.clone()).await.unwrap();
    let first = lab.rt.card().unwrap();
    let again = lab.start_detached(vec![item(ZEYNEP)]).await.unwrap_err();
    assert_eq!(again.to_string(), LIST_BUSY);
    assert_eq!(
        lab.rt.card().unwrap().nonce,
        first.nonce,
        "the first card stays"
    );
    assert_eq!(lab.cards.load(SeqCst), 1);
    lab.rt.stop();
    assert!(lab.screen.sent().is_empty());
}

#[tokio::test]
async fn list_needs_mode_c_and_a_clear_list() {
    let dir = tempfile::tempdir().unwrap();
    let one = || vec![item(AYSE)];
    let mut off = mode_c(15);
    off.permissions.whatsapp.send_list = false;
    off.permissions.whatsapp.send_each = true;
    assert_eq!(
        faithful(dir.path(), off, &one()).refusal(one()).await,
        NO_LIST
    );
    let mut hidden = mode_c(15);
    hidden.permissions.patient_text = false;
    assert_eq!(
        faithful(dir.path(), hidden, &one()).refusal(one()).await,
        reflexdesk::tenant::NO_PATIENT_TEXT
    );
    // Two items for one chat name cannot be told apart.
    let twice = vec![item(AYSE), item(AYSE)];
    assert_eq!(
        faithful(dir.path(), mode_c(15), &twice)
            .refusal(twice.clone())
            .await,
        SAME_CHAT
    );
    // More items than the cap: one card never lists them.
    let three = vec![item(AYSE), item(MEHMET), item(ZEYNEP)];
    assert_eq!(
        faithful(dir.path(), mode_c(2), &three)
            .refusal(three.clone())
            .await,
        OVER_CAP
    );
    // A line break may press Enter halfway through the message.
    let lines = vec![Item {
        chat: AYSE.into(),
        text: "Merhaba\nNasılsınız?".into(),
    }];
    assert_eq!(
        faithful(dir.path(), mode_c(15), &lines)
            .refusal(lines.clone())
            .await,
        ONE_LINE
    );
    // A message longer than a send may check is refused before its card.
    let long = vec![Item {
        chat: AYSE.into(),
        text: "a".repeat(1501),
    }];
    assert_eq!(
        faithful(dir.path(), mode_c(15), &long)
            .refusal(long.clone())
            .await,
        TOO_LONG
    );
    // A message the card could only show masked.
    let masked = vec![Item {
        chat: AYSE.into(),
        text: "Yazın: ayse@example.com".into(),
    }];
    assert_eq!(
        faithful(dir.path(), mode_c(15), &masked)
            .refusal(masked.clone())
            .await,
        MASKED
    );
}

#[test]
fn gaps_stay_in_the_human_range() {
    let range = reflexdesk::grant::HUMAN_GAP;
    assert!(*range.start() >= Duration::from_secs(20) && *range.end() <= Duration::from_secs(90));
    let gaps: Vec<Duration> = (0..200).map(|_| reflexdesk::grant::gap(&range)).collect();
    assert!(gaps.iter().all(|g| range.contains(g)));
    assert!(gaps.iter().any(|g| *g != gaps[0]), "random, not fixed");
}

#[tokio::test]
async fn mcp_origin_cannot_start_a_list() {
    let dir = tempfile::tempdir().unwrap();
    let items = vec![item(AYSE)];
    let lab = faithful(dir.path(), mode_c(15), &items);
    let end = lab
        .rt
        .send_list("mcp".into(), items, Origin::Mcp)
        .await
        .unwrap_err();
    assert_eq!(end.to_string(), NO_MCP);
    assert_eq!(lab.cards.load(SeqCst), 0, "no card");
    assert!(lab.screen.sent().is_empty());
}

#[tokio::test]
async fn a_failed_dispatch_is_not_sent_but_counted() {
    let dir = tempfile::tempdir().unwrap();
    let items = vec![item(AYSE), item(MEHMET), item(ZEYNEP)];
    let mut screen = Screen::new(&[AYSE, MEHMET, ZEYNEP]);
    // Mehmet's send passes the check, then the window refuses the input.
    screen.refuses_at = Some(2);
    let lab = open_on(
        dir.path(),
        mode_c(15),
        screen,
        items.iter().map(|i| i.text.clone()).collect(),
    );
    let out = lab.approve(items).await.unwrap();
    assert_eq!(lab.screen.sent(), vec![text(AYSE), text(ZEYNEP)]);
    assert_eq!(out["sent"], 2);
    assert_eq!(out["skipped"], 1);
    // Reported as not sent, with the plain reason.
    let events = lab.events.lock().unwrap().join("\n");
    assert!(
        events.contains("not sent: The window refused the input"),
        "{events}"
    );
    // The cap counts it: a send may have left before the failure.
    assert_eq!(Counter::in_dir(dir.path()).today().unwrap(), 3);
}
