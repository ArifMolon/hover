//! A tenant's WhatsApp send modes at the review seam: mode A drafts and never
//! sends, mode B shows the chat and the full message on one card per send, a
//! mode that is off refuses, and a plain build or another window is unchanged.
use anyhow::Result;
use async_trait::async_trait;
use reflexdesk::{
    engine::*,
    guard::Interlock,
    model::*,
    platform::{BrowserPage, DesktopDriver},
    providers::AgentMove,
    settings::{Keys, Prefs},
    tenant::{whatsapp_window, TenantSettings, NO_PATIENT_TEXT},
    whatsapp::{
        self, Gate, BOX_NOT_EMPTY, DRAFT_ONLY, MASKED, NOT_THE_BOX, NO_ADDRESS, NO_BOX, NO_CHAT,
        NO_PREFILL, NO_TAB, NO_WHATSAPP, TOO_LONG,
    },
};
use std::sync::{
    atomic::{AtomicBool, Ordering::SeqCst},
    Arc, Mutex,
};
use tokio::time::{sleep, Duration};

const CHAT: &str = "Ayşe Yılmaz";
const OTHER: &str = "Mehmet Kaya";
const MESSAGE: &str = "Merhaba Ayşe Hanım, randevunuz yarın saat 10:00'da.";

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x, y, w, h }
}

/// WhatsApp Web in Chrome (tab strip, toolbar, a banner, the chat header),
/// the WhatsApp desktop app, or a plain app: the message box (el_002), its
/// Send button (el_003) and an Archive button (el_004).
struct Screen {
    app: &'static str,
    title: &'static str,
    address: Option<&'static str>,
    /// The page area under the browser's toolbar; `None` outside a browser.
    document: Option<Rect>,
    /// Names on the chat header's row.
    header: Vec<&'static str>,
    values: Vec<String>,
    /// The open chat changes: another name in the header.
    switched: AtomicBool,
    sent: Mutex<Vec<Gesture>>,
}
fn whatsapp_web() -> Screen {
    Screen {
        app: "Google Chrome",
        title: "(2) WhatsApp",
        address: Some("https://web.whatsapp.com/"),
        document: Some(rect(0., 80., 1000., 620.)),
        header: vec![CHAT],
        values: vec![MESSAGE.into()],
        switched: AtomicBool::new(false),
        sent: Mutex::default(),
    }
}
fn whatsapp_app() -> Screen {
    Screen {
        app: "WhatsApp",
        title: "WhatsApp",
        address: None,
        document: None,
        ..whatsapp_web()
    }
}
fn notes_app() -> Screen {
    Screen {
        app: "Notes",
        title: "Weekly",
        address: None,
        document: None,
        ..whatsapp_web()
    }
}
/// A browser page whose address cannot be read.
fn unknown_page() -> Screen {
    Screen {
        title: "Inbox",
        address: None,
        ..whatsapp_web()
    }
}
impl Screen {
    fn window(&self) -> WindowInfo {
        WindowInfo {
            id: 6,
            pid: 17,
            app: self.app.into(),
            title: self.title.into(),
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
        let span = |text: &str, r: Rect| Span {
            text: text.into(),
            rect: r,
        };
        let mut spans = vec![
            // A WhatsApp banner over the message column.
            span("Computer not connected", rect(420., 84., 300., 12.)),
            span("Chats", rect(20., 100., 80., 20.)),
        ];
        let mut targets = vec![];
        if self.document.is_some() {
            // Browser chrome over the message column: the tab and a toolbar button.
            spans.push(span(
                "(2) Ayşe | WhatsApp Business",
                rect(420., 10., 200., 20.),
            ));
            spans.push(span("Mehmet K. (tab)", rect(440., 12., 120., 20.)));
            targets.push(target(
                "Reload",
                "AXButton",
                rect(440., 45., 30., 25.),
                false,
            ));
        }
        let header: Vec<&str> = if self.switched.load(SeqCst) {
            vec![OTHER]
        } else {
            self.header.clone()
        };
        for (i, name) in header.iter().enumerate() {
            spans.push(span(name, rect(420. + 200. * i as f64, 100., 180., 20.)));
        }
        spans.push(span(
            "click here for contact info",
            rect(420., 122., 200., 14.),
        ));
        spans.push(span("Dişim hâlâ ağrıyor", rect(430., 400., 300., 20.)));
        Frame {
            window: self.window(),
            source: "fixture".into(),
            document: self.document,
            targets: [
                vec![
                    target(
                        "Search input textbox",
                        "AXTextField",
                        rect(10., 140., 300., 30.),
                        true,
                    ),
                    target(
                        "Type a message",
                        "AXTextArea",
                        rect(440., 650., 480., 30.),
                        true,
                    ),
                    target("Send", "AXButton", rect(940., 650., 40., 30.), false),
                    target("Archive", "AXButton", rect(500., 300., 80., 25.), false),
                    // Right of the lowest field, in its row: el_005.
                    target(
                        "Voice message",
                        "AXButton",
                        rect(982., 650., 14., 30.),
                        false,
                    ),
                ],
                targets,
            ]
            .concat(),
            spans,
            field_values: self.box_values(),
            ..Default::default()
        }
    }
    /// What was typed lands in the box.
    fn box_values(&self) -> Vec<String> {
        let typed = self.sent().into_iter().find_map(|g| match g {
            Gesture::Type { text, .. } => Some(text),
            _ => None,
        });
        typed.map_or_else(|| self.values.clone(), |text| vec![text])
    }
    fn sent(&self) -> Vec<Gesture> {
        self.sent.lock().unwrap().clone()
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
        Ok(self.address.map(|a| BrowserPage {
            window: self.window(),
            document: a.into(),
            tabs: 1,
            tab_ids: vec![],
            links: None,
            restricted: false,
        }))
    }
    fn dispatch(&self, _: &WindowInfo, a: &Action, l: &Interlock, t: u64) -> Result<()> {
        anyhow::ensure!(l.live(t), "Stopped");
        self.sent.lock().unwrap().push(a.gesture.clone());
        Ok(())
    }
}

/// Presses Enter or clicks the control the step names. With `moves`, the
/// planner's agent loop runs them in turn, then finishes.
#[derive(Default)]
struct Hands {
    planner: bool,
    moves: Mutex<Vec<AgentMove>>,
    /// The last line of each history the planner was shown.
    history: Mutex<Vec<String>>,
}
#[async_trait]
impl Brain for Hands {
    async fn route(
        &self,
        _: &Session<'_>,
        _: &str,
        _: &reflexdesk::workflow::PlanningContext,
    ) -> Result<(Lane, bool)> {
        Ok((Lane::DesktopReflex, self.planner))
    }
    async fn next_move(
        &self,
        _: &Session<'_>,
        _: &str,
        history: &[String],
        _: Option<&Frame>,
        _: &reflexdesk::workflow::PlanningContext,
    ) -> Result<AgentMove> {
        if let Some(last) = history.last() {
            self.history.lock().unwrap().push(last.clone());
        }
        let mut moves = self.moves.lock().unwrap();
        Ok(if moves.is_empty() {
            AgentMove::Done {
                answer: "Done".into(),
            }
        } else {
            moves.remove(0)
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
        f: &Frame,
        s: &Step,
        _: Option<&str>,
        _: bool,
    ) -> Result<Pick> {
        let choice = match s.goal.strip_prefix("Click ") {
            Some(name) => f
                .targets
                .iter()
                .find(|t| t.label == name)
                .unwrap()
                .id
                .clone(),
            None => "press_enter".into(),
        };
        Ok(Pick {
            choice,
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
    hands: Arc<Hands>,
    _dir: tempfile::TempDir,
}
fn open(screen: Screen, tenant: Option<TenantSettings>) -> Lab {
    open_with(screen, tenant, Hands::default())
}
fn open_with(screen: Screen, tenant: Option<TenantSettings>, hands: Hands) -> Lab {
    // Never start the MCP servers this computer lists.
    reflexdesk::sources::use_none();
    let dir = tempfile::tempdir().unwrap();
    let screen = Arc::new(screen);
    let hands = Arc::new(hands);
    let rt = Runtime::new(
        dir.path().into(),
        screen.clone(),
        Keys::default(),
        Prefs {
            screen: true,
            ..Prefs::default()
        },
        hands.clone(),
        Arc::new(|_, _| {}),
    )
    .unwrap();
    *rt.mode.lock().unwrap() = Mode::Drive;
    rt.set_tenant(tenant.map(Arc::new));
    Lab {
        rt: Arc::new(rt),
        screen,
        hands,
        _dir: dir,
    }
}
impl Lab {
    fn brain_history(&self) -> Vec<String> {
        self.hands.history.lock().unwrap().clone()
    }
    fn start(&self, goal: &str) -> tokio::task::JoinHandle<Result<serde_json::Value>> {
        let rt = self.rt.clone();
        let goal = goal.to_string();
        tokio::spawn(async move { rt.run("w".into(), goal, Origin::Local).await })
    }
    /// The run's card, or its end when it ends without one.
    async fn card(
        &self,
        job: &mut tokio::task::JoinHandle<Result<serde_json::Value>>,
    ) -> Result<Review, Result<serde_json::Value>> {
        for _ in 0..400 {
            if let Some(card) = self.rt.card() {
                return Ok(card);
            }
            if job.is_finished() {
                return Err(job.await.unwrap());
            }
            sleep(Duration::from_millis(5)).await;
        }
        panic!("Neither a card nor an end")
    }
}

impl Lab {
    /// The sentence a run refuses with, before any card or input.
    async fn refusal(&self, goal: &str) -> String {
        let mut job = self.start(goal);
        let end = self.card(&mut job).await.expect_err("no card");
        assert!(self.screen.sent().is_empty(), "{goal}");
        end.expect_err("a refusal").to_string()
    }
    /// The card a run shows; nothing is sent before it is answered.
    async fn shows(
        &self,
        goal: &str,
    ) -> (Review, tokio::task::JoinHandle<Result<serde_json::Value>>) {
        let mut job = self.start(goal);
        let card = self.card(&mut job).await.expect("a card");
        assert!(self.screen.sent().is_empty(), "{goal}");
        (card, job)
    }
    /// Allow the card and wait for the run.
    async fn allow(
        &self,
        card: &Review,
        job: tokio::task::JoinHandle<Result<serde_json::Value>>,
    ) -> Result<serde_json::Value> {
        self.rt.respond(&card.nonce, true).unwrap();
        tokio::time::timeout(Duration::from_secs(10), job)
            .await
            .expect("the run ends")
            .unwrap()
    }
}

fn tenant(patient_text: bool, draft: bool, send_each: bool) -> TenantSettings {
    let mut t = TenantSettings::safe("myra-dental");
    t.permissions.patient_text = patient_text;
    t.permissions.whatsapp.draft = draft;
    t.permissions.whatsapp.send_each = send_each;
    t
}
fn mode_a() -> Option<TenantSettings> {
    Some(tenant(true, true, false))
}
fn mode_b() -> Option<TenantSettings> {
    Some(tenant(true, false, true))
}
fn modes_off() -> Option<TenantSettings> {
    Some(tenant(true, false, false))
}

/// Steps through `Run::desktop`.
const ENTER: &str = "Press Enter in the open chat";
const SEND: &str = "Click Send";
/// A goal the planner's agent loop works on.
const REPLY: &str = "Reply to Ayşe in the open chat";

fn planned(moves: Vec<AgentMove>) -> Hands {
    Hands {
        planner: true,
        moves: Mutex::new(moves),
        ..Default::default()
    }
}
fn type_move(target: &str, submit: bool) -> AgentMove {
    AgentMove::Type {
        goal: "Type the reply".into(),
        target: Some(target.into()),
        text: MESSAGE.into(),
        submit,
        reason: String::new(),
    }
}
fn key(key: &str) -> AgentMove {
    AgentMove::Hotkey {
        key: key.into(),
        reason: String::new(),
    }
}
fn click(target: &str) -> AgentMove {
    AgentMove::Click {
        goal: "Click the control".into(),
        target: Some(target.into()),
        double: false,
        reason: String::new(),
    }
}
const BOX: &str = "el_002";
const SEND_BUTTON: &str = "el_003";
const SEARCH: &str = "el_001";

fn indexed(screen: &Screen) -> Frame {
    let mut f = screen.frame();
    f.index().unwrap();
    f
}
fn on(f: &Frame, id: &str, gesture: Gesture) -> Action {
    Action {
        target: f.find(id).unwrap().clone(),
        gesture,
    }
}
fn typing(submit: bool) -> Gesture {
    Gesture::Type {
        text: MESSAGE.into(),
        submit,
    }
}
fn bare(gesture: Gesture, r: Rect) -> Action {
    Action {
        target: Target {
            role: "AXButton".into(),
            rect: r,
            ..Default::default()
        },
        gesture,
    }
}
fn enter() -> Action {
    bare(Gesture::Enter, rect(0., 0., 1000., 700.))
}
/// A shortcut to the window, as `Action::resolve` makes it.
fn shortcut(key: &str) -> Action {
    let mut a = bare(
        Gesture::Shortcut { key: key.into() },
        rect(0., 0., 1000., 700.),
    );
    a.target.role = "window".into();
    a
}
fn permissions(t: Option<TenantSettings>) -> reflexdesk::tenant::Permissions {
    t.unwrap().permissions
}

#[tokio::test]
async fn mode_a_never_dispatches_enter() {
    // Run::desktop: Enter and the Send button.
    for goal in [ENTER, SEND] {
        let lab = open(whatsapp_web(), mode_a());
        assert_eq!(lab.refusal(goal).await, DRAFT_ONLY, "{goal}");
    }
    // The planner: a type-and-send is typed as a draft after a card naming
    // the chat, and its history says it was not sent.
    let empty_box = || Screen {
        values: vec![],
        ..whatsapp_web()
    };
    let lab = open_with(empty_box(), mode_a(), planned(vec![type_move(BOX, true)]));
    let (card, job) = lab.shows(REPLY).await;
    assert!(card.label.contains(CHAT), "{}", card.label);
    assert!(
        card.details.starts_with("Type in ") && card.details.contains(MESSAGE),
        "{}",
        card.details
    );
    let end = lab.allow(&card, job).await;
    assert_eq!(lab.screen.sent(), [typing(false)], "{end:?}");
    let history = lab.brain_history();
    assert!(
        history.iter().all(|h| !h.contains("Sent once"))
            && history.first().is_some_and(|h| h.contains("not sent")),
        "{history:?} {end:?}"
    );
    // The planner's Enter variants, space, a Send click, and tab then space.
    for (moves, why) in [
        (vec![key("enter")], DRAFT_ONLY),
        (vec![key("space")], DRAFT_ONLY),
        (vec![click(SEND_BUTTON)], DRAFT_ONLY),
        (vec![key("tab"), key("space")], NO_TAB),
    ] {
        let lab = open_with(whatsapp_web(), mode_a(), planned(moves));
        assert_eq!(lab.refusal(REPLY).await, why);
    }
    // An icon-only Send with no label, or a screen-grid cell, in the
    // composer row is a send; an emoji button left of the box is not.
    let p = permissions(mode_a());
    let f = indexed(&whatsapp_web());
    for role in ["AXButton", "grid", "ocr"] {
        let mut icon = bare(Gesture::Click, rect(940., 655., 30., 20.));
        icon.target.role = role.into();
        assert_eq!(
            whatsapp::gate(&p, &f, &[], &mut icon),
            Gate::Refuse(DRAFT_ONLY)
        );
    }
    let mut emoji = bare(Gesture::Click, rect(380., 655., 30., 20.));
    assert_eq!(whatsapp::gate(&p, &f, &[], &mut emoji), Gate::Pass);
}

#[tokio::test]
async fn mode_b_card_holds_chat_and_text() {
    let holds = |card: &Review| {
        assert!(card.label.contains(CHAT), "{}", card.label);
        assert!(
            card.details.contains(CHAT) && card.details.contains(MESSAGE),
            "{}",
            card.details
        );
    };
    for goal in [ENTER, SEND] {
        let lab = open(whatsapp_web(), mode_b());
        let (card, job) = lab.shows(goal).await;
        holds(&card);
        let _ = lab.allow(&card, job).await;
        // One message per card: one input.
        assert_eq!(lab.screen.sent().len(), 1, "{goal}");
    }
    // The planner: a type-and-send into an empty box, Enter and space.
    for (m, values, sent) in [
        (type_move(BOX, true), vec![], typing(true)),
        (
            key("enter"),
            vec![MESSAGE.to_string()],
            Gesture::Shortcut {
                key: "enter".into(),
            },
        ),
        (
            key("space"),
            vec![MESSAGE.to_string()],
            Gesture::Shortcut {
                key: "space".into(),
            },
        ),
    ] {
        let screen = Screen {
            values,
            ..whatsapp_web()
        };
        let lab = open_with(screen, mode_b(), planned(vec![m]));
        let (card, job) = lab.shows(REPLY).await;
        holds(&card);
        let _ = lab.allow(&card, job).await;
        assert_eq!(lab.screen.sent(), [sent]);
    }
    let p = permissions(mode_b());
    let f = indexed(&whatsapp_web());
    // Tab is allowed when sending is.
    assert_eq!(
        whatsapp::gate(&p, &f, &[], &mut shortcut("tab")),
        Gate::Pass
    );
    // No single message in the box, or one too long to read whole.
    for values in [vec![], vec![MESSAGE.into(), "Ayşe".into()]] {
        assert_eq!(
            whatsapp::gate(&p, &f, &values, &mut enter()),
            Gate::Refuse(NO_BOX)
        );
    }
    assert_eq!(
        whatsapp::gate(&p, &f, &["a".repeat(1600)], &mut enter()),
        Gate::Refuse(TOO_LONG)
    );
}

#[tokio::test]
async fn chat_name_comes_from_the_header() {
    // Not the tab strip, the toolbar or a banner over the column.
    assert_eq!(
        whatsapp::open_chat(&indexed(&whatsapp_web())).as_deref(),
        Some(CHAT)
    );
    assert_eq!(
        whatsapp::open_chat(&indexed(&whatsapp_app())).as_deref(),
        Some(CHAT)
    );
    // Two names on the header row, or none: no name, and no send.
    let p = permissions(mode_b());
    for header in [vec![CHAT, OTHER], vec![]] {
        let f = indexed(&Screen {
            header,
            ..whatsapp_web()
        });
        assert_eq!(whatsapp::open_chat(&f), None);
        assert_eq!(
            whatsapp::gate(&p, &f, &[MESSAGE.into()], &mut enter()),
            Gate::Refuse(NO_CHAT)
        );
    }
    // A browser that gives no page area has only chrome to read from.
    let f = indexed(&Screen {
        document: None,
        ..whatsapp_web()
    });
    assert_eq!(whatsapp::open_chat(&f), None);
}

#[tokio::test]
async fn only_the_message_box_drafts_or_sends() {
    let f = indexed(&whatsapp_web());
    for p in [permissions(mode_a()), permissions(mode_b())] {
        // Typing a search follows the normal path.
        let mut search = on(&f, SEARCH, typing(false));
        assert_eq!(whatsapp::gate(&p, &f, &[], &mut search), Gate::Pass);
        // A type-and-send anywhere but the message box refuses.
        let mut search = on(&f, SEARCH, typing(true));
        assert_eq!(
            whatsapp::gate(&p, &f, &[], &mut search),
            Gate::Refuse(NOT_THE_BOX)
        );
    }
    // A type-and-send into a box that already holds text would send more
    // than the card shows: it refuses.
    let p = permissions(mode_b());
    let mut send = on(&f, BOX, typing(true));
    assert_eq!(
        whatsapp::gate(&p, &f, &["Eski taslak".into()], &mut send),
        Gate::Refuse(BOX_NOT_EMPTY)
    );
    assert!(matches!(
        whatsapp::gate(&p, &f, &[], &mut send),
        Gate::Card { .. }
    ));
    // Mode A types it as a draft whatever the box holds.
    let p = permissions(mode_a());
    let mut draft = on(&f, BOX, typing(true));
    assert!(matches!(
        whatsapp::gate(&p, &f, &["Eski taslak".into()], &mut draft),
        Gate::Card { .. }
    ));
    assert_eq!(draft.gesture, typing(false));
    // The planner typing a search gets today's card, no WhatsApp card.
    let search = |t| open_with(whatsapp_web(), t, planned(vec![type_move(SEARCH, false)]));
    let typed = outcome(&search(mode_b()), REPLY).await;
    assert_eq!(typed, outcome(&search(None), REPLY).await);
    assert_eq!(typed.1, [typing(false)]);
}

#[tokio::test]
async fn mode_off_refuses() {
    for goal in [ENTER, SEND] {
        let lab = open(whatsapp_web(), modes_off());
        assert_eq!(lab.refusal(goal).await, NO_WHATSAPP, "{goal}");
    }
    let lab = open_with(
        whatsapp_web(),
        modes_off(),
        planned(vec![type_move(BOX, false)]),
    );
    assert_eq!(lab.refusal(REPLY).await, NO_WHATSAPP);
    let f = indexed(&whatsapp_web());
    let off = permissions(modes_off());
    assert_eq!(
        whatsapp::gate(&off, &f, &[], &mut shortcut("paste")),
        Gate::Refuse(NO_WHATSAPP)
    );
    assert_eq!(
        whatsapp::gate(&off, &f, &[], &mut shortcut("tab")),
        Gate::Refuse(NO_TAB)
    );
    // Patient text off: every mode refuses, whatever else is on.
    let closed = tenant(false, true, true).permissions;
    assert_eq!(
        whatsapp::gate(&closed, &f, &[], &mut on(&f, BOX, typing(false))),
        Gate::Refuse(NO_PATIENT_TEXT)
    );
    let lab = open(whatsapp_web(), Some(tenant(false, true, true)));
    let mut job = lab.start(ENTER);
    assert!(lab.card(&mut job).await.unwrap_err().is_err());
    assert!(lab.screen.sent().is_empty());
    // Moving around a chat is not a message step.
    let mut scroll = bare(Gesture::Scroll { lines: -6 }, rect(0., 0., 1000., 700.));
    assert_eq!(whatsapp::gate(&off, &f, &[], &mut scroll), Gate::Pass);
    // A paste in mode A is a draft.
    let a = permissions(mode_a());
    assert!(matches!(
        whatsapp::gate(&a, &f, &[], &mut shortcut("paste")),
        Gate::Card { .. }
    ));
}

#[tokio::test]
async fn prefilled_whatsapp_links() {
    const LINK: &str = "https://wa.me/905551112233?text=Merhaba%20Ay%C5%9Fe";
    for url in [
        LINK,
        "https://api.whatsapp.com/send?phone=905551112233&text=Merhaba%20Ay%C5%9Fe",
        "https://web.whatsapp.com/send?phone=905551112233&text=Merhaba%20Ay%C5%9Fe",
        "whatsapp://send?phone=905551112233&text=Merhaba%20Ay%C5%9Fe",
    ] {
        let Gate::Card { label, details } = whatsapp::url_gate(&permissions(mode_a()), url) else {
            panic!("a draft card for {url}")
        };
        assert!(label.contains("905551112233"), "{label}");
        assert!(details.contains("Merhaba Ayşe"), "{details}");
        assert_eq!(
            whatsapp::url_gate(&permissions(mode_b()), url),
            Gate::Refuse(NO_PREFILL)
        );
        assert_eq!(
            whatsapp::url_gate(&tenant(false, true, true).permissions, url),
            Gate::Refuse(NO_PATIENT_TEXT)
        );
    }
    for url in [
        "https://wa.me/905551112233",
        "https://example.com/?text=hello",
    ] {
        assert_eq!(
            whatsapp::url_gate(&permissions(modes_off()), url),
            Gate::Pass
        );
    }
    // Through the launcher: a card in mode A, a refusal with drafts off.
    let open_link = || AgentMove::OpenUrl {
        url: LINK.into(),
        reason: String::new(),
    };
    let lab = open_with(notes_app(), mode_a(), planned(vec![open_link()]));
    let (card, job) = lab.shows("Message Ayşe on WhatsApp").await;
    assert!(card.label.contains("905551112233"), "{}", card.label);
    assert!(card.details.contains("Merhaba Ayşe"), "{}", card.details);
    lab.rt.respond(&card.nonce, false).unwrap();
    let _ = job.await;
    let lab = open_with(notes_app(), mode_b(), planned(vec![open_link()]));
    assert_eq!(lab.refusal("Message Ayşe on WhatsApp").await, NO_PREFILL);
}

#[tokio::test]
async fn unknown_address_fails_closed_for_sends_only() {
    assert_eq!(whatsapp_window("Google Chrome", "Inbox", None), None);
    assert_eq!(
        whatsapp_window("Google Chrome", "Docs", Some("https://docs.example.com/")),
        Some(false)
    );
    assert_eq!(whatsapp_window("WhatsApp", "WhatsApp", None), Some(true));
    // A send refuses.
    let lab = open(unknown_page(), mode_b());
    assert_eq!(lab.refusal(ENTER).await, NO_ADDRESS);
    // Any other step behaves as in a plain build.
    assert_eq!(
        outcome(&open(unknown_page(), mode_b()), "Click Archive").await,
        outcome(&open(unknown_page(), None), "Click Archive").await
    );
}

/// What a run does: its card's reason, if any, and the inputs sent once
/// the card is allowed.
async fn outcome(lab: &Lab, goal: &str) -> (Option<String>, Vec<Gesture>) {
    let mut job = lab.start(goal);
    let reason = match lab.card(&mut job).await {
        Ok(card) => {
            assert!(!card.label.contains(CHAT) && !card.details.contains(CHAT));
            let _ = lab.allow(&card, job).await;
            Some(card.reason)
        }
        Err(_) => None,
    };
    (reason, lab.screen.sent())
}

#[tokio::test]
async fn switching_chat_discards_the_send() {
    let lab = open(whatsapp_web(), mode_b());
    let (card, job) = lab.shows(ENTER).await;
    lab.screen.switched.store(true, SeqCst);
    let end = lab.allow(&card, job).await;
    assert!(
        end.as_ref()
            .is_err_and(|e| e.to_string().contains("Screen changed")),
        "{end:?}"
    );
    assert!(lab.screen.sent().is_empty());
}

#[tokio::test]
async fn desktop_app_named_whatsapp() {
    let lab = open(whatsapp_app(), mode_b());
    let (card, job) = lab.shows(ENTER).await;
    assert!(card.label.contains(CHAT) && card.details.contains(MESSAGE));
    let _ = lab.allow(&card, job).await;
    assert_eq!(lab.screen.sent(), [Gesture::Enter]);
    let lab = open(whatsapp_app(), mode_a());
    assert_eq!(lab.refusal(ENTER).await, DRAFT_ONLY);
}

#[tokio::test]
async fn plain_build_unchanged() {
    // No tenant on WhatsApp, and a tenant on another app: today's cards.
    let setups = || [(whatsapp_web(), None), (notes_app(), mode_b())];
    for (screen, t) in setups() {
        let (reason, sent) = outcome(&open(screen, t), ENTER).await;
        assert_eq!(reason.as_deref(), Some("Enter may submit a form"));
        assert_eq!(sent, [Gesture::Enter]);
    }
    for (m, gesture) in [
        (type_move(BOX, false), typing(false)),
        (click(SEND_BUTTON), Gesture::Click),
        (
            key("enter"),
            Gesture::Shortcut {
                key: "enter".into(),
            },
        ),
    ] {
        let mut seen = Vec::new();
        for (screen, t) in setups() {
            let lab = open_with(screen, t, planned(vec![m.clone()]));
            let (reason, sent) = outcome(&lab, REPLY).await;
            assert!(reason.is_some());
            assert_eq!(sent, std::slice::from_ref(&gesture));
            seen.push(reason);
        }
        assert_eq!(seen[0], seen[1], "{m:?}");
    }
}

/// A browser page with an unreadable address and no chat header: not
/// recognisably WhatsApp.
fn unknown_other_page() -> Screen {
    Screen {
        header: vec![],
        ..unknown_page()
    }
}

#[tokio::test]
async fn unknown_page_without_whatsapp_signs() {
    // Space and a click right of the lowest field behave as in a plain build.
    for m in [key("space"), click("el_005")] {
        let run = |t| open_with(unknown_other_page(), t, planned(vec![m.clone()]));
        let tenant = outcome(&run(mode_b()), REPLY).await;
        assert_eq!(tenant, outcome(&run(None), REPLY).await, "{m:?}");
        assert_eq!(tenant.1.len(), 1, "{m:?}");
    }
    // Enter and a labelled Send still refuse.
    let lab = open(unknown_other_page(), mode_b());
    assert_eq!(lab.refusal(ENTER).await, NO_ADDRESS);
    let lab = open(unknown_other_page(), mode_b());
    assert_eq!(lab.refusal(SEND).await, NO_ADDRESS);
    // A page that shows a chat header refuses every send.
    let lab = open_with(unknown_page(), mode_b(), planned(vec![key("space")]));
    assert_eq!(lab.refusal(REPLY).await, NO_ADDRESS);
}

#[tokio::test]
async fn send_button_beside_the_box_row() {
    // A Send button a little above the box's own rect is still a send.
    let f = indexed(&whatsapp_web());
    let mut offset = bare(Gesture::Click, rect(940., 630., 30., 20.));
    assert_eq!(
        whatsapp::gate(&permissions(mode_a()), &f, &[], &mut offset),
        Gate::Refuse(DRAFT_ONLY)
    );
}

#[tokio::test]
async fn text_parameter_in_any_case() {
    let Gate::Card { details, .. } = whatsapp::url_gate(
        &permissions(mode_a()),
        "https://wa.me/905551112233?TEXT=Merhaba",
    ) else {
        panic!("a draft card")
    };
    assert!(details.contains("Merhaba"), "{details}");
    assert_eq!(
        whatsapp::url_gate(
            &permissions(mode_b()),
            "https://api.whatsapp.com/send?Phone=905551112233&Text=Merhaba"
        ),
        Gate::Refuse(NO_PREFILL)
    );
}

#[tokio::test]
async fn masked_message_refuses() {
    // The card could only show "[address]": no card, no send.
    let lab = open(
        Screen {
            values: vec!["Bilgi için: info@klinik.example".into()],
            ..whatsapp_web()
        },
        mode_b(),
    );
    assert_eq!(lab.refusal(ENTER).await, MASKED);
}
