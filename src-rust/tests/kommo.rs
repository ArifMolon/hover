//! Kommo / amoCRM in a tenant build, at the review seam: every input step
//! gets a card, a change's card names the lead, the field and the new value,
//! and a step whose lead or field cannot be read refuses. A plain build or
//! another window is unchanged, and no Rust code calls a Kommo host.
use anyhow::Result;
use async_trait::async_trait;
use reflexdesk::{
    engine::*,
    guard::Interlock,
    kommo::{
        self, MASKED, NOTHING_TO_SAVE, NOT_EXACT, NO_DRAG, NO_ENTER, NO_FIELD, NO_KEY, NO_LEAD,
        NO_LINES, NO_RELAY, UNKNOWN_CONTROL,
    },
    model::*,
    platform::{BrowserLink, BrowserPage, DesktopDriver, LaunchInfo},
    providers::AgentMove,
    settings::{Keys, Prefs},
    tenant::{kommo_window, TenantSettings},
    whatsapp::Gate,
};
use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering::SeqCst},
    Arc, Mutex,
};
use tokio::time::{sleep, Duration};

const LEAD: &str = "Ayşe Yılmaz";
const LEAD_URL: &str = "https://myra.kommo.com/leads/detail/4521";

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x, y, w, h }
}

/// A Kommo lead in Chrome: a Leads link (el_001), the Country field with
/// its name beside it (el_002), the Language field named by its own label
/// (el_003), the stage list (el_004) and one of its stages (el_005), Save
/// (el_006), Delete (el_007), the feed's composer (el_008) with its Send
/// button (el_009), a field with no name (el_010), a stage on the stage bar
/// that is a link with no address (el_011), and a link back to this same
/// lead (el_012).
struct Screen {
    app: &'static str,
    title: &'static str,
    address: Option<&'static str>,
    /// The composer's mode, written left of it.
    composer: &'static str,
    /// Text the page shows besides its fields: a logo, say.
    signs: Vec<&'static str>,
    /// What the Country field holds before anything is typed; typing lands
    /// after it.
    country: Option<&'static str>,
    /// Values other fields hold.
    others: Vec<&'static str>,
    /// The page moved: the Country field is somewhere else.
    moved: AtomicBool,
    /// Someone switches the composer to chat once text is typed.
    switch_to_chat: bool,
    /// The tab now shows another lead, under the same title.
    elsewhere: AtomicBool,
    /// Once text is typed, another app comes to the front.
    leave_after_type: bool,
    /// A stage on the stage bar carries the same label as the Leads link.
    stage_named_leads: bool,
    sent: Mutex<Vec<Action>>,
}
fn kommo_lead() -> Screen {
    Screen {
        app: "Google Chrome",
        title: "Ayşe Yılmaz - Kommo",
        address: Some(LEAD_URL),
        composer: "Note:",
        signs: vec![],
        country: None,
        others: vec![],
        moved: AtomicBool::new(false),
        switch_to_chat: false,
        elsewhere: AtomicBool::new(false),
        leave_after_type: false,
        stage_named_leads: false,
        sent: Mutex::default(),
    }
}
/// The pipeline board: no lead open.
fn kommo_board() -> Screen {
    Screen {
        title: "Leads - Kommo",
        address: Some("https://myra.kommo.com/leads/pipeline/1"),
        ..kommo_lead()
    }
}
fn amocrm_lead() -> Screen {
    Screen {
        title: "Сделка #7",
        address: Some("https://clinic.amocrm.ru/leads/detail/7"),
        ..kommo_lead()
    }
}
/// A Kommo page whose address cannot be read and whose title does not say
/// Kommo; its logo does.
fn kommo_unknown() -> Screen {
    Screen {
        title: "Ayşe Yılmaz",
        address: None,
        signs: vec!["kommo"],
        ..kommo_lead()
    }
}
/// A browser page whose address cannot be read, with no Kommo sign.
fn unknown_other() -> Screen {
    Screen {
        title: "Inbox",
        address: None,
        ..kommo_lead()
    }
}
fn notes_app() -> Screen {
    Screen {
        app: "Notes",
        title: "Weekly",
        address: None,
        ..kommo_lead()
    }
}
impl Screen {
    fn typed(&self) -> bool {
        self.sent()
            .iter()
            .any(|g| matches!(g, Gesture::Type { .. }))
    }
    fn window(&self) -> WindowInfo {
        let (app, title) = if self.leave_after_type && self.typed() {
            ("Notes", "Weekly")
        } else {
            (self.app, self.title)
        };
        WindowInfo {
            id: 8,
            pid: 21,
            app: app.into(),
            title: title.into(),
            bounds: rect(0., 0., 1200., 800.),
        }
    }
    fn country_y(&self) -> f64 {
        if self.moved.load(SeqCst) {
            330.
        } else {
            200.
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
        let country_y = self.country_y();
        let mode = if self.switch_to_chat && self.typed() {
            "Chat:"
        } else {
            self.composer
        };
        let mut spans = vec![
            span("Country", rect(120., country_y + 4., 100., 16.)),
            span(mode, rect(540., 657., 50., 16.)),
            span("Called on Monday", rect(600., 400., 300., 16.)),
            // Each input shows on the page, so the agent loop sees it land.
            span(
                &format!("{} updates", self.sent().len()),
                rect(1100., 770., 80., 12.),
            ),
        ];
        for (i, s) in self.signs.iter().enumerate() {
            spans.push(span(s, rect(10., 82. + 14. * i as f64, 60., 12.)));
        }
        Frame {
            window: self.window(),
            source: "fixture".into(),
            document: Some(rect(0., 80., 1200., 720.)),
            targets: vec![
                target("Leads", "AXLink", rect(10., 100., 60., 20.), false),
                target(
                    "Text field",
                    "AXTextField",
                    rect(300., country_y, 250., 24.),
                    true,
                ),
                target("Language", "AXTextField", rect(300., 240., 250., 24.), true),
                target(
                    "Initial contact",
                    "AXPopUpButton",
                    rect(120., 150., 200., 24.),
                    false,
                ),
                target(
                    "Qualified",
                    "AXMenuItem",
                    rect(120., 176., 200., 20.),
                    false,
                ),
                target("Save", "AXButton", rect(120., 600., 80., 30.), false),
                target("Delete", "AXButton", rect(220., 600., 80., 30.), false),
                target(
                    "Write here",
                    "AXTextArea",
                    rect(600., 650., 400., 30.),
                    true,
                ),
                target("Send", "AXButton", rect(1010., 650., 60., 30.), false),
                target(
                    "Text field",
                    "AXTextField",
                    rect(800., 300., 200., 24.),
                    true,
                ),
                target("Won", "AXLink", rect(340., 150., 60., 24.), false),
                target("Overview", "AXLink", rect(420., 150., 80., 24.), false),
                target("Reminder", "AXCheckBox", rect(600., 500., 100., 20.), false),
            ]
            .into_iter()
            .chain(
                self.stage_named_leads
                    .then(|| target("Leads", "AXLink", rect(420., 180., 60., 20.), false)),
            )
            .collect(),
            spans,
            field_values: self.values(),
            ..Default::default()
        }
    }
    /// The lead's name field, other fields, Country, then whatever else
    /// was typed. Text typed into Country lands after what it held.
    fn values(&self) -> Vec<String> {
        let mut country = self.country.map(String::from);
        let mut typed = Vec::new();
        for a in self.sent.lock().unwrap().iter() {
            if let Gesture::Type { text, .. } = &a.gesture {
                if a.target.rect.x == 300. && a.target.label == "Text field" {
                    country = Some(format!("{}{text}", country.unwrap_or_default()));
                } else {
                    typed.push(text.clone());
                }
            }
        }
        std::iter::once(LEAD.to_string())
            .chain(self.others.iter().map(|v| v.to_string()))
            .chain(country)
            .chain(typed)
            .collect()
    }
    fn sent(&self) -> Vec<Gesture> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .map(|a| a.gesture.clone())
            .collect()
    }
    fn page(&self) -> Option<String> {
        if self.elsewhere.load(SeqCst) {
            return Some("https://myra.kommo.com/leads/detail/9999".into());
        }
        self.address.map(String::from)
    }
}
fn link(label: &str, url: &str, navigation: bool) -> BrowserLink {
    BrowserLink {
        url: url.into(),
        label: label.into(),
        navigation,
        ..Default::default()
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
    fn launch_info(&self, _: Option<u32>) -> Result<LaunchInfo> {
        let w = self.window();
        Ok(LaunchInfo {
            app: w.app,
            pid: w.pid,
            title: w.title,
            document: self.page().unwrap_or_default(),
            window: w.id as u32,
        })
    }
    fn browser_page(&self, read_links: bool) -> Result<Option<BrowserPage>> {
        // The Leads link goes to another page, Overview to this same lead;
        // the stage bar's Won has no address.
        let links = vec![
            link("Leads", "https://myra.kommo.com/leads/", false),
            link("Overview", &format!("{LEAD_URL}#overview"), false),
        ];
        Ok(self.page().map(|a| BrowserPage {
            window: self.window(),
            document: a,
            tabs: 1,
            tab_ids: vec![],
            links: read_links.then_some(links),
            restricted: false,
        }))
    }
    fn dispatch(&self, _: &WindowInfo, a: &Action, l: &Interlock, t: u64) -> Result<()> {
        anyhow::ensure!(l.live(t), "Stopped");
        self.sent.lock().unwrap().push(a.clone());
        Ok(())
    }
}

/// Clicks the control a desktop step names, scrolls, or presses Enter; a
/// control that is not on the screen is not found. With `moves`, the
/// planner's agent loop runs them in turn, then finishes.
#[derive(Default)]
struct Hands {
    planner: bool,
    moves: Mutex<Vec<AgentMove>>,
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
        _: &[String],
        _: Option<&Frame>,
        _: &reflexdesk::workflow::PlanningContext,
    ) -> Result<AgentMove> {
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
        let found = match s.goal.strip_prefix("Click ") {
            Some(name) => f
                .targets
                .iter()
                .find(|t| t.label == name)
                .map(|t| t.id.clone()),
            None if s.goal.starts_with("Scroll") => Some("scroll_down".into()),
            None => Some("press_enter".into()),
        };
        Ok(Pick {
            confidence: if found.is_some() { 0.97 } else { 0.3 },
            choice: found.unwrap_or_else(|| "escalate_planner".into()),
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
    _dir: tempfile::TempDir,
}
fn open(screen: Screen, tenant: Option<TenantSettings>, mode: Mode, hands: Hands) -> Lab {
    // Never start the MCP servers this computer lists.
    reflexdesk::sources::use_none();
    let dir = tempfile::tempdir().unwrap();
    let screen = Arc::new(screen);
    let rt = Runtime::new(
        dir.path().into(),
        screen.clone(),
        Keys::default(),
        Prefs {
            screen: true,
            ..Prefs::default()
        },
        Arc::new(hands),
        Arc::new(|_, _| {}),
    )
    .unwrap();
    *rt.mode.lock().unwrap() = mode;
    rt.set_tenant(tenant.map(Arc::new));
    Lab {
        rt: Arc::new(rt),
        screen,
        _dir: dir,
    }
}
fn planned(moves: Vec<AgentMove>) -> Hands {
    Hands {
        planner: true,
        moves: Mutex::new(moves),
    }
}
fn desk() -> Hands {
    Hands::default()
}

/// A tenant with patient text on (Kommo is withheld otherwise).
fn clinic(send_each: bool) -> Option<TenantSettings> {
    let mut t = TenantSettings::safe("myra-dental");
    t.permissions.patient_text = true;
    t.permissions.whatsapp.draft = true;
    t.permissions.whatsapp.send_each = send_each;
    Some(t)
}

/// What a run did when every card was allowed.
struct Walk {
    cards: Vec<Review>,
    /// How many inputs had gone out when each card showed.
    before: Vec<usize>,
    end: Result<Value>,
    sent: Vec<Gesture>,
}
impl Lab {
    async fn walk(&self, goal: &str) -> Walk {
        self.walk_with(goal, |_| true).await
    }
    /// `answer(i)` allows or denies the i-th card; it may change the screen.
    async fn walk_with(&self, goal: &str, answer: impl Fn(usize) -> bool) -> Walk {
        let rt = self.rt.clone();
        let goal = goal.to_string();
        let mut job = tokio::spawn(async move { rt.run("w".into(), goal, Origin::Local).await });
        let (mut cards, mut before) = (Vec::new(), Vec::new());
        let mut last = String::new();
        for _ in 0..2000 {
            if let Some(card) = self.rt.card().filter(|c| c.nonce != last) {
                before.push(self.screen.sent().len());
                last.clone_from(&card.nonce);
                let allow = answer(cards.len());
                self.rt.respond(&card.nonce, allow).unwrap();
                cards.push(card);
                continue;
            }
            if job.is_finished() {
                break;
            }
            sleep(Duration::from_millis(5)).await;
        }
        let end = tokio::time::timeout(Duration::from_secs(10), &mut job)
            .await
            .expect("the run ends")
            .unwrap();
        Walk {
            cards,
            before,
            end,
            sent: self.screen.sent(),
        }
    }
    /// The sentence a run refuses with, after `cards` allowed cards.
    async fn refusal(&self, goal: &str, cards: usize) -> String {
        let walk = self.walk(goal).await;
        assert_eq!(walk.cards.len(), cards, "{goal}: {:?}", labels(&walk));
        assert!(walk.sent.len() <= cards, "{goal}: {:?}", walk.sent);
        walk.end.expect_err("a refusal").to_string()
    }
}
fn labels(w: &Walk) -> Vec<&str> {
    w.cards.iter().map(|c| c.label.as_str()).collect()
}

const GOAL: &str = "Update the lead in Kommo";
const COUNTRY: &str = "el_002";
const LANGUAGE: &str = "el_003";
const STAGES: &str = "el_004";
const QUALIFIED: &str = "el_005";
const SAVE: &str = "el_006";
const DELETE: &str = "el_007";
const COMPOSER: &str = "el_008";
const SEND: &str = "el_009";
const NAMELESS: &str = "el_010";

fn type_into(target: &str, text: &str) -> AgentMove {
    AgentMove::Type {
        goal: "Fill the field".into(),
        target: Some(target.into()),
        text: text.into(),
        submit: false,
        reason: String::new(),
    }
}
fn type_and_enter(target: &str, text: &str) -> AgentMove {
    AgentMove::Type {
        goal: "Fill the field".into(),
        target: Some(target.into()),
        text: text.into(),
        submit: true,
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
fn double(target: &str) -> AgentMove {
    AgentMove::Click {
        goal: "Open the control".into(),
        target: Some(target.into()),
        double: true,
        reason: String::new(),
    }
}
fn key(key: &str) -> AgentMove {
    AgentMove::Hotkey {
        key: key.into(),
        reason: String::new(),
    }
}
fn scroll() -> AgentMove {
    AgentMove::Scroll {
        direction: "down".into(),
        reason: String::new(),
    }
}
fn drag(target: &str, to: &str) -> AgentMove {
    AgentMove::Drag {
        goal: "Move the lead".into(),
        target: Some(target.into()),
        drag_to: to.into(),
    }
}

fn names(card: &Review, parts: &[&str]) {
    for part in parts {
        assert!(
            card.label.contains(part) && card.details.contains(part),
            "{part:?} missing from {:?} / {:?}",
            card.label,
            card.details
        );
    }
}

const WON: &str = "el_011";
const SAME_LEAD: &str = "el_012";
const CHECKBOX: &str = "el_013";
const STAGE_LEADS: &str = "el_014";

#[tokio::test]
async fn kommo_card_names_lead_field_value() {
    // Story 21 and 22 on the planner's path: typed fields, a stage picked
    // from its list, then Save; nothing goes out before its card.
    let lab = open(
        kommo_lead(),
        clinic(false),
        Mode::Drive,
        planned(vec![
            type_into(COUNTRY, "Germany"),
            type_into(LANGUAGE, "German"),
            click(STAGES),
            click(QUALIFIED),
            click(SAVE),
        ]),
    );
    let walk = lab.walk(GOAL).await;
    walk.end.as_ref().expect("the run finishes");
    assert_eq!(walk.cards.len(), 5, "{:?}", labels(&walk));
    assert_eq!(walk.before, [0, 1, 2, 3, 4]);
    assert_eq!(walk.sent.len(), 5);
    let lead = ["Lead #4521", LEAD];
    names(
        &walk.cards[0],
        &[&lead[..], &["Country", "Germany"]].concat(),
    );
    // Typing lands after what the field holds, and the card says so.
    for text in [&walk.cards[0].label, &walk.cards[0].details] {
        assert!(
            text.contains("after any text the field already holds"),
            "{text}"
        );
    }
    assert!(walk.cards[0].details.contains("Field: Country"));
    assert!(walk.cards[0].details.contains("Adds: Germany"));
    names(
        &walk.cards[1],
        &[&lead[..], &["Language", "German"]].concat(),
    );
    // Opening the list changes no field; picking a stage names list and stage.
    names(&walk.cards[2], &[&lead[..], &["Initial contact"]].concat());
    names(
        &walk.cards[3],
        &[&lead[..], &["Initial contact", "Qualified"]].concat(),
    );
    // Save names everything it keeps, and says it keeps other changes too.
    names(
        &walk.cards[4],
        &[
            &lead[..],
            &["Save", "Country", "Germany", "Language", "Qualified"],
        ]
        .concat(),
    );
    assert!(walk.cards[4]
        .details
        .contains("Save also stores any other unsaved change on this lead"));

    // Story 23: a note typed in the composer, kept with Send, even where the
    // clinic does not allow sending messages.
    let lab = open(
        kommo_lead(),
        clinic(false),
        Mode::Drive,
        planned(vec![
            type_into(COMPOSER, "Called, comes on Monday"),
            click(SEND),
        ]),
    );
    let walk = lab.walk(GOAL).await;
    walk.end.as_ref().expect("the note is kept");
    names(&walk.cards[0], &[LEAD, "Note", "Called, comes on Monday"]);
    names(
        &walk.cards[1],
        &[LEAD, "Send", "Note", "Called, comes on Monday"],
    );
    assert_eq!(walk.sent.len(), 2);

    // amoCRM: the title gives no name, the address gives the lead.
    let lab = open(
        amocrm_lead(),
        clinic(false),
        Mode::Drive,
        planned(vec![type_into(LANGUAGE, "Türkçe")]),
    );
    let walk = lab.walk(GOAL).await;
    names(&walk.cards[0], &["Lead #7", "Language", "Türkçe"]);
}

#[test]
fn kommo_lead_comes_from_the_address() {
    let lead = |title: &str| kommo::lead(title, Some(LEAD_URL));
    let named = Some("Lead #4521 \"Ayşe Yılmaz\" (name from title, unconfirmed)".to_string());
    assert_eq!(lead("Ayşe Yılmaz - Kommo"), named);
    // Browser chrome after the Kommo marker, and a count before the name.
    assert_eq!(lead("Ayşe Yılmaz - Kommo - Google Chrome"), named);
    assert_eq!(lead("Ayşe Yılmaz | Kommo — Mozilla Firefox"), named);
    assert_eq!(
        lead("(3) Inbox - Kommo").as_deref(),
        Some("Lead #4521 \"Inbox\" (name from title, unconfirmed)")
    );
    // No Kommo marker, a generic title, or a name that carries an id: the
    // id from the address only.
    for title in [
        "Ayşe Yılmaz",
        "Kommo",
        "Leads - Kommo",
        "Mehmet (#9999) - Kommo",
        "#9999 Mehmet - Kommo",
    ] {
        assert_eq!(lead(title).as_deref(), Some("Lead #4521"), "{title}");
    }
    assert_eq!(kommo::lead("Ayşe Yılmaz - Kommo", None), None);
    assert_eq!(
        kommo::lead(
            "Leads - Kommo",
            Some("https://myra.kommo.com/leads/pipeline/1")
        ),
        None
    );
}

#[tokio::test]
async fn kommo_input_always_confirms() {
    // Yolo: the guard allows everything, yet every input step on Kommo shows
    // a card first, and one input goes out after it.
    for m in [
        scroll(),
        click("el_001"),
        click(COUNTRY),
        key("find"),
        key("escape"),
        key("reload"),
        type_into(COUNTRY, "Germany"),
        click(STAGES),
    ] {
        let lab = open(
            kommo_lead(),
            clinic(false),
            Mode::Yolo,
            planned(vec![m.clone()]),
        );
        let walk = lab.walk(GOAL).await;
        assert_eq!(walk.cards.len(), 1, "{m:?}: {:?}", labels(&walk));
        assert_eq!(walk.before, [0], "{m:?}");
        assert_eq!(walk.sent.len(), 1, "{m:?}");
        assert!(walk.cards[0].label.starts_with("Kommo: "), "{m:?}");
        assert!(walk.cards[0].label.contains("Lead #4521"), "{m:?}");
    }
    // The same on the desktop path, and on the direct shortcut path.
    for goal in ["Click Leads", "reload", "browser back"] {
        let lab = open(kommo_lead(), clinic(false), Mode::Yolo, desk());
        let walk = lab.walk(goal).await;
        assert_eq!(walk.cards.len(), 1, "{goal}");
        assert!(walk.cards[0].label.starts_with("Kommo: "), "{goal}");
        assert_eq!((walk.before[0], walk.sent.len()), (0, 1), "{goal}");
    }

    // A step whose change cannot be named refuses before any input.
    for (m, why) in [
        (key("enter"), NO_ENTER),
        (type_and_enter(COUNTRY, "Germany"), NO_ENTER),
        (key("paste"), NO_KEY),
        (key("backspace"), NO_KEY),
        (key("space"), NO_KEY),
        (key("undo"), NO_KEY),
        (key("left"), NO_KEY),
        (key("right"), NO_KEY),
        (drag("el_001", "Save"), NO_DRAG),
        (double(COUNTRY), UNKNOWN_CONTROL),
        (click(DELETE), UNKNOWN_CONTROL),
        // A stage on the stage bar is a link with no address.
        (click(WON), UNKNOWN_CONTROL),
        // A link to this same lead is not navigation either.
        (click(SAME_LEAD), UNKNOWN_CONTROL),
        (type_into(NAMELESS, "Germany"), NO_FIELD),
        (click(SAVE), NOTHING_TO_SAVE),
    ] {
        let lab = open(
            kommo_lead(),
            clinic(false),
            Mode::Yolo,
            planned(vec![m.clone()]),
        );
        assert_eq!(lab.refusal(GOAL, 0).await, why, "{m:?}");
        assert!(lab.screen.sent().is_empty(), "{m:?}");
    }
    let lab = open(kommo_lead(), clinic(false), Mode::Yolo, desk());
    assert_eq!(lab.refusal("Press Enter", 0).await, NO_ENTER);
    let lab = open(kommo_lead(), clinic(false), Mode::Yolo, desk());
    assert_eq!(lab.refusal("Click Won", 0).await, UNKNOWN_CONTROL);

    // Text with a line break or tab never reaches Kommo.
    let lab = open(
        kommo_lead(),
        clinic(false),
        Mode::Yolo,
        planned(vec![type_into(COUNTRY, "Germany\nWon")]),
    );
    lab.refusal(GOAL, 0).await;
    assert!(lab.screen.sent().is_empty());
    let f = {
        let mut f = kommo_lead().frame();
        f.index().unwrap();
        f
    };
    for text in ["a\nb", "a\rb", "a\tb"] {
        let a = Action {
            target: f.find(COUNTRY).unwrap().clone(),
            gesture: Gesture::Type {
                text: text.into(),
                submit: false,
            },
        };
        let page = kommo::Page {
            lead: Some("Lead #4521"),
            address: Some(LEAD_URL),
            fields: &[],
            links: &[],
        };
        assert_eq!(
            kommo::gate(
                &clinic(false).unwrap().permissions,
                &page,
                &f,
                &a,
                &kommo::Ledger::default()
            ),
            Gate::Refuse(NO_LINES),
            "{text:?}"
        );
    }

    // No lead open (the pipeline board): a change refuses, a look does not.
    let lab = open(
        kommo_board(),
        clinic(false),
        Mode::Yolo,
        planned(vec![type_into(COUNTRY, "Germany")]),
    );
    assert_eq!(lab.refusal(GOAL, 0).await, NO_LEAD);
    let lab = open(
        kommo_board(),
        clinic(false),
        Mode::Yolo,
        planned(vec![scroll()]),
    );
    let walk = lab.walk(GOAL).await;
    assert_eq!((walk.cards.len(), walk.sent.len()), (1, 1));

    // A denied card ends the run: nothing is sent, nothing is kept.
    let lab = open(
        kommo_lead(),
        clinic(false),
        Mode::Yolo,
        planned(vec![type_into(COUNTRY, "Germany"), click(SAVE)]),
    );
    let walk = lab.walk_with(GOAL, |_| false).await;
    assert_eq!(walk.cards.len(), 1);
    assert!(walk.sent.is_empty());
    assert!(walk.end.is_err());
}

#[tokio::test]
async fn kommo_pending_changes_show_on_every_card() {
    // Kommo may keep a typed value when the focus leaves the field: every
    // later card lists what is still unsaved.
    for next in [
        key("reload"),
        key("back"),
        key("escape"),
        key("tab"),
        click("el_001"),
        click(LANGUAGE),
        click(STAGES),
        type_into(LANGUAGE, "German"),
    ] {
        let lab = open(
            kommo_lead(),
            clinic(false),
            Mode::Yolo,
            planned(vec![type_into(COUNTRY, "Germany"), next.clone()]),
        );
        let walk = lab.walk(GOAL).await;
        assert_eq!(walk.cards.len(), 2, "{next:?}: {:?}", labels(&walk));
        let card = &walk.cards[1];
        for text in [&card.label, &card.details] {
            assert!(
                text.contains("may also save")
                    && text.contains("Country")
                    && text.contains("Germany"),
                "{next:?}: {text}"
            );
        }
        assert!(!walk.cards[0].label.contains("may also save"));
    }
}

#[tokio::test]
async fn kommo_typing_into_a_filled_field_stops() {
    // Typing lands after what Country held: the next step refuses.
    let lab = open(
        Screen {
            country: Some("Fr"),
            ..kommo_lead()
        },
        clinic(false),
        Mode::Yolo,
        planned(vec![type_into(COUNTRY, "Germany"), click(SAVE)]),
    );
    assert_eq!(lab.refusal(GOAL, 1).await, NOT_EXACT);
    assert_eq!(lab.screen.sent().len(), 1);
    // Another field holding the same value does not hide it.
    let lab = open(
        Screen {
            country: Some("Fr"),
            others: vec!["Germany"],
            ..kommo_lead()
        },
        clinic(false),
        Mode::Yolo,
        planned(vec![type_into(COUNTRY, "Germany"), key("reload")]),
    );
    assert_eq!(lab.refusal(GOAL, 1).await, NOT_EXACT);
    assert_eq!(lab.screen.sent().len(), 1);
}

#[tokio::test]
async fn kommo_send_from_the_chat_follows_whatsapp_modes() {
    // The composer in chat mode sends to the patient: only with send_each.
    let chat = || Screen {
        composer: "Chat:",
        ..kommo_lead()
    };
    let moves = || planned(vec![type_into(COMPOSER, "Merhaba"), click(SEND)]);
    let lab = open(chat(), clinic(false), Mode::Drive, moves());
    assert_eq!(lab.refusal(GOAL, 1).await, NO_RELAY);
    assert_eq!(lab.screen.sent().len(), 1);
    let lab = open(chat(), clinic(true), Mode::Drive, moves());
    let walk = lab.walk(GOAL).await;
    walk.end.as_ref().expect("sent after its card");
    names(&walk.cards[1], &[LEAD, "Send", "Chat", "Merhaba"]);
    assert_eq!(walk.before, [0, 1]);
    // Typed as a note, then the composer is switched to chat: Send reads the
    // mode again and refuses.
    let lab = open(
        Screen {
            switch_to_chat: true,
            ..kommo_lead()
        },
        clinic(false),
        Mode::Drive,
        moves(),
    );
    let walk = lab.walk(GOAL).await;
    assert!(walk.cards[0].label.contains("Note"));
    assert_eq!(walk.cards.len(), 1);
    assert_eq!(walk.end.unwrap_err().to_string(), NO_RELAY);
    assert_eq!(walk.sent.len(), 1);
}

#[tokio::test]
async fn kommo_masked_value_refuses() {
    let lab = open(
        kommo_lead(),
        clinic(false),
        Mode::Drive,
        planned(vec![type_into(COUNTRY, "ayse.yilmaz@example.com")]),
    );
    assert_eq!(lab.refusal(GOAL, 0).await, MASKED);
}

#[tokio::test]
async fn kommo_unknown_address() {
    // A page that shows Kommo but whose address cannot be read: no lead.
    let lab = open(
        kommo_unknown(),
        clinic(false),
        Mode::Yolo,
        planned(vec![type_into(COUNTRY, "Germany")]),
    );
    assert_eq!(lab.refusal(GOAL, 0).await, NO_LEAD);
    // No Kommo sign: a step that would change a Kommo lead refuses, as
    // `patient_window` fails closed: typing, saving, deleting, a checkbox, a
    // list and its options, and a link that does not leave the page.
    for (m, why) in [
        (type_into(COUNTRY, "Germany"), kommo::NO_ADDRESS),
        (click(SAVE), kommo::NO_ADDRESS),
        (click(DELETE), kommo::NO_ADDRESS),
        (click(CHECKBOX), kommo::NO_ADDRESS),
        (click(STAGES), kommo::NO_ADDRESS),
        (click(QUALIFIED), kommo::NO_ADDRESS),
        (double(COUNTRY), kommo::NO_ADDRESS),
        (drag("el_001", "Save"), kommo::NO_ADDRESS),
        (key("paste"), kommo::NO_ADDRESS),
        (click(WON), UNKNOWN_CONTROL),
    ] {
        let lab = open(
            unknown_other(),
            clinic(false),
            Mode::Drive,
            planned(vec![m.clone()]),
        );
        assert_eq!(lab.refusal(GOAL, 0).await, why, "{m:?}");
    }
    // Scrolling, keys that only move and a click into a field: as in a plain
    // build. A link needs the page's links, which an unreadable page lacks.
    for m in [scroll(), key("escape"), key("find"), click(COUNTRY)] {
        let run = |t| open(unknown_other(), t, Mode::Drive, planned(vec![m.clone()]));
        let tenant = run(clinic(false)).walk(GOAL).await;
        let plain = run(None).walk(GOAL).await;
        assert_eq!(
            tenant.cards.iter().map(|c| &c.reason).collect::<Vec<_>>(),
            plain.cards.iter().map(|c| &c.reason).collect::<Vec<_>>(),
            "{m:?}"
        );
        assert_eq!(tenant.sent, plain.sent, "{m:?}");
        assert_eq!(tenant.sent.len(), 1, "{m:?}");
    }
}

#[tokio::test]
async fn kommo_screen_looked_different_stops() {
    // Story 26: the control the step names is not there: the run stops with
    // the existing plain sentence and clicks nothing else.
    let lab = open(kommo_lead(), clinic(false), Mode::Drive, desk());
    let end = lab.refusal("Click Mark as lost", 0).await;
    assert_eq!(end, "Target is still ambiguous. No action taken.");
    // The page moves after the card: the step is discarded.
    let lab = open(
        kommo_lead(),
        clinic(false),
        Mode::Drive,
        planned(vec![type_into(COUNTRY, "Germany")]),
    );
    let walk = lab
        .walk_with(GOAL, |_| {
            lab.screen.moved.store(true, SeqCst);
            true
        })
        .await;
    let end = walk.end.unwrap_err().to_string();
    assert!(end.contains("screen changed"), "{end}");
    assert!(walk.sent.is_empty());
    // The tab shows another lead after the card, under the same title: the
    // step is discarded (agent loop and desktop path).
    for (hands, goal) in [
        (planned(vec![type_into(COUNTRY, "Germany")]), GOAL),
        (desk(), "Click Leads"),
    ] {
        let lab = open(kommo_lead(), clinic(false), Mode::Drive, hands);
        let walk = lab
            .walk_with(goal, |_| {
                lab.screen.elsewhere.store(true, SeqCst);
                true
            })
            .await;
        assert_eq!(walk.cards.len(), 1, "{goal}");
        assert_eq!(walk.end.unwrap_err().to_string(), kommo::PAGE_CHANGED);
        assert!(walk.sent.is_empty(), "{goal}");
    }
    // Kommo's own refusals say the screen looked different.
    for why in [NO_LEAD, NO_FIELD, UNKNOWN_CONTROL] {
        assert!(
            why.starts_with("This Kommo screen looks different"),
            "{why}"
        );
    }
}

#[test]
fn no_kommo_api_host() {
    // The only HTTP a tenant's settings can point Rust code at is a source:
    // one on a Kommo or amoCRM host refuses the whole document.
    let doc = |url: &str| {
        format!(
            r#"{{"schema_version":1,"tenant":"myra-dental","issued_at":"x","permissions":{{}},
            "sources":[{{"name":"crm","kind":"http-mcp","url":"{url}","auth":"oauth"}}]}}"#
        )
    };
    for url in [
        "https://myra.kommo.com/api/v4/leads",
        "https://KOMMO.COM./mcp",
        "https://api-c.kommo.com/mcp",
        "https://clinic.amocrm.ru/api/v4/leads",
        "https://www.amocrm.com/mcp",
    ] {
        assert!(
            reflexdesk::tenant::parse(&doc(url), "myra-dental").is_err(),
            "{url}"
        );
    }
    assert!(reflexdesk::tenant::parse(&doc("https://mcp.semroi.com/mcp"), "myra-dental").is_ok());
    // No Rust source outside this allow list names a Kommo or amoCRM host,
    // and the Kommo module has no HTTP client at all.
    const ALLOWED: [&str; 2] = [
        // The domains `patient_window`, `kommo_window` and `kommo_host` match.
        "tenant.rs",
        // A planner-notes test fixture: "Kommo is at myra.kommo.com".
        "workflow.rs",
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let host = regex::Regex::new(r"(?i)kommo\.com|amocrm\.(?:com|ru)").unwrap();
    let mut stack = vec![root.clone()];
    let mut read = 0;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let name = path.file_name().unwrap().to_str().unwrap();
                assert!(
                    ALLOWED.contains(&name) || !host.is_match(&text),
                    "{}",
                    path.display()
                );
                read += 1;
            }
        }
    }
    assert!(read > 50);
    let module = std::fs::read_to_string(root.join("kommo.rs")).unwrap();
    for client in ["reqwest::Client", "settings::http", ".send()", "Client::"] {
        assert!(!module.contains(client), "{client}");
    }
}

#[tokio::test]
async fn plain_build_unchanged() {
    // No tenant on Kommo, and a tenant on another app: today's cards and inputs.
    for m in [
        type_into(COUNTRY, "Germany"),
        click(SAVE),
        click("el_001"),
        click(WON),
        key("enter"),
        scroll(),
    ] {
        let mut seen = Vec::new();
        for (screen, t) in [(kommo_lead(), None), (notes_app(), clinic(true))] {
            let lab = open(screen, t, Mode::Drive, planned(vec![m.clone()]));
            let walk = lab.walk(GOAL).await;
            assert!(walk.cards.iter().all(|c| !c.label.starts_with("Kommo")));
            seen.push((
                walk.cards
                    .iter()
                    .map(|c| c.reason.clone())
                    .collect::<Vec<_>>(),
                walk.sent,
            ));
        }
        assert_eq!(seen[0], seen[1], "{m:?}");
        assert_eq!(seen[0].1.len(), 1, "{m:?}");
    }
    let lab = open(kommo_lead(), None, Mode::Drive, desk());
    let walk = lab.walk("Press Enter").await;
    assert_eq!(walk.cards[0].reason, "Enter may submit a form");
    assert_eq!(walk.sent, [Gesture::Enter]);
    // The direct shortcut in Yolo, without a tenant: no card.
    let lab = open(kommo_lead(), None, Mode::Yolo, desk());
    let walk = lab.walk("reload").await;
    assert!(walk.cards.is_empty());
    assert_eq!(walk.sent.len(), 1);
}

#[test]
fn kommo_windows() {
    let lead = Some(LEAD_URL);
    assert_eq!(kommo_window("Google Chrome", "x", lead), Some(true));
    assert_eq!(
        kommo_window(
            "Safari",
            "x",
            Some("https://clinic.amocrm.com/leads/detail/3")
        ),
        Some(true)
    );
    assert_eq!(kommo_window("Kommo", "Kommo", None), Some(true));
    assert_eq!(
        kommo_window("Google Chrome", "x", Some("https://kommo.com.evil.io/")),
        Some(false)
    );
    assert_eq!(kommo_window("Notes", "Weekly", None), Some(false));
    assert_eq!(kommo_window("Google Chrome", "Inbox", None), None);
}

#[tokio::test]
async fn kommo_typing_is_checked_right_after_it_lands() {
    // The Type is the run's last step: the check after dispatch still stops
    // the run when the text landed after what the field held.
    let lab = open(
        Screen {
            country: Some("Fr"),
            ..kommo_lead()
        },
        clinic(false),
        Mode::Yolo,
        planned(vec![type_into(COUNTRY, "Germany")]),
    );
    assert_eq!(lab.refusal(GOAL, 1).await, NOT_EXACT);
    assert_eq!(lab.screen.sent().len(), 1);
    // An empty field: the run finishes.
    let lab = open(
        kommo_lead(),
        clinic(false),
        Mode::Yolo,
        planned(vec![type_into(COUNTRY, "Germany")]),
    );
    lab.walk(GOAL).await.end.expect("typed into an empty field");
    // Windows lists an empty field as "": still an empty field.
    let lab = open(
        Screen {
            country: Some(""),
            ..kommo_lead()
        },
        clinic(false),
        Mode::Yolo,
        planned(vec![type_into(COUNTRY, "Germany")]),
    );
    lab.walk(GOAL)
        .await
        .end
        .expect("an empty field listed as empty text");
    // Text with any control character never reaches Kommo.
    let f = {
        let mut f = kommo_lead().frame();
        f.index().unwrap();
        f
    };
    let a = Action {
        target: f.find(COUNTRY).unwrap().clone(),
        gesture: Gesture::Type {
            text: "Germ\u{7}any".into(),
            submit: false,
        },
    };
    let page = kommo::Page {
        lead: Some("Lead #4521"),
        address: Some(LEAD_URL),
        fields: &[],
        links: &[],
    };
    assert_eq!(
        kommo::gate(
            &clinic(false).unwrap().permissions,
            &page,
            &f,
            &a,
            &kommo::Ledger::default()
        ),
        Gate::Refuse(NO_LINES)
    );
}

#[tokio::test]
async fn kommo_leaving_with_unsaved_changes_refuses() {
    // Unsaved changes on the lead: opening a page or an app refuses.
    for leave in [
        AgentMove::OpenUrl {
            url: "https://example.com/".into(),
            reason: String::new(),
        },
        AgentMove::OpenApp {
            app: "Notes".into(),
            reason: String::new(),
        },
    ] {
        let lab = open(
            kommo_lead(),
            clinic(false),
            Mode::Yolo,
            planned(vec![type_into(COUNTRY, "Germany"), leave.clone()]),
        );
        let goal = "Update the lead in Kommo, then open Notes";
        assert_eq!(lab.refusal(goal, 1).await, kommo::NO_LEAVE, "{leave:?}");
        assert_eq!(lab.screen.sent().len(), 1, "{leave:?}");
    }
    // Another app came to the front: a step there refuses.
    let lab = open(
        Screen {
            leave_after_type: true,
            ..kommo_lead()
        },
        clinic(false),
        Mode::Yolo,
        planned(vec![type_into(COUNTRY, "Germany"), click(DELETE)]),
    );
    assert_eq!(lab.refusal(GOAL, 1).await, kommo::NO_LEAVE);
    assert_eq!(lab.screen.sent().len(), 1);
    // Opening a Kommo lead with nothing unsaved: a card that names the URL.
    let lab = open(
        kommo_lead(),
        clinic(false),
        Mode::Yolo,
        planned(vec![AgentMove::OpenUrl {
            url: "https://myra.kommo.com/leads/detail/77".into(),
            reason: String::new(),
        }]),
    );
    let walk = lab.walk(GOAL).await;
    assert_eq!(walk.cards.len(), 1, "{:?}", labels(&walk));
    assert!(walk.cards[0]
        .label
        .contains("https://myra.kommo.com/leads/detail/77"));
    assert!(walk.cards[0].label.starts_with("Kommo: "));
}

#[tokio::test]
async fn kommo_link_must_be_the_clicked_one() {
    // A stage named like the Leads link: the label no longer picks out one
    // link, so neither click counts as navigation.
    for target in [STAGE_LEADS, "el_001"] {
        let lab = open(
            Screen {
                stage_named_leads: true,
                ..kommo_lead()
            },
            clinic(false),
            Mode::Yolo,
            planned(vec![click(target)]),
        );
        assert_eq!(lab.refusal(GOAL, 0).await, UNKNOWN_CONTROL, "{target}");
    }
}
