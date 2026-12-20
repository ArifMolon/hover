//! Tenant permissions in the engine: the patient-text gate and the admin's
//! notes in the planner context. A plain build has no tenant and no gate.
use anyhow::Result;
use async_trait::async_trait;
use reflexdesk::{
    engine::*,
    guard::Interlock,
    model::*,
    platform::{BrowserLink, BrowserPage, DesktopDriver, Display},
    providers::AgentMove,
    settings::{Keys, Prefs},
    tenant::{Tenant, TenantSettings, NOTES_LIMIT, NO_PATIENT_TEXT, WITHHELD},
    workflow::PlanningContext,
};
use std::sync::{Arc, Mutex};

const PATIENT: &str = "Ayşe: my tooth still hurts after the filling";

/// What the browser says about its front page.
#[derive(Clone, Copy)]
enum Page {
    /// The observed window's page, at this address.
    Same(&'static str),
    /// Another window of the same browser, at this address.
    Other(&'static str),
    Missing,
    Fails,
}

/// One front window with a patient's chat line on it.
struct Clinic {
    app: &'static str,
    title: &'static str,
    page: Page,
    /// What `browser_page_on` answers; `page` when unset.
    display_page: Option<Page>,
    displays_read: Mutex<Vec<u32>>,
}
fn clinic(app: &'static str, title: &'static str, page: Page) -> Clinic {
    Clinic {
        app,
        title,
        page,
        display_page: None,
        displays_read: Mutex::default(),
    }
}
fn window(id: u64, app: &str, title: &str) -> WindowInfo {
    WindowInfo {
        id,
        pid: 17,
        app: app.into(),
        title: title.into(),
        bounds: Rect {
            x: 0.,
            y: 0.,
            w: 1000.,
            h: 700.,
        },
    }
}
impl Clinic {
    fn frame(&self) -> Frame {
        Frame {
            window: window(6, self.app, self.title),
            source: "fixture".into(),
            spans: vec![Span {
                text: PATIENT.into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }
    fn answer(&self, page: Page, links: bool) -> Result<Option<BrowserPage>> {
        let (id, address) = match page {
            Page::Same(a) => (6, a),
            Page::Other(a) => (7, a),
            Page::Missing => return Ok(None),
            Page::Fails => anyhow::bail!("Accessibility timed out"),
        };
        Ok(Some(BrowserPage {
            window: window(id, self.app, self.title),
            document: address.into(),
            tabs: 1,
            tab_ids: vec![],
            links: links.then(|| {
                vec![BrowserLink {
                    url: "https://example.com/chat/1".into(),
                    label: PATIENT.into(),
                    ..Default::default()
                }]
            }),
            restricted: false,
        }))
    }
}
impl DesktopDriver for Clinic {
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
    fn observe_display(&self, _: u32, _: bool) -> Result<Frame> {
        Ok(self.frame())
    }
    fn displays(&self, _: bool) -> Result<Vec<Display>> {
        Ok((1..=2)
            .map(|id| Display {
                id,
                name: format!("Screen {id}"),
                primary: id == 1,
                widget: false,
                windows: vec![window(6, self.app, self.title)],
            })
            .collect())
    }
    fn browser_page(&self, links: bool) -> Result<Option<BrowserPage>> {
        self.answer(self.page, links)
    }
    fn browser_page_on(&self, display: u32) -> Result<Option<BrowserPage>> {
        self.displays_read.lock().unwrap().push(display);
        self.answer(self.display_page.unwrap_or(self.page), true)
    }
    fn dispatch(&self, _: &WindowInfo, _: &Action, _: &Interlock, _: u64) -> Result<()> {
        unreachable!("no test here acts on the screen")
    }
}

/// Records what reached the model and finishes at once.
#[derive(Default)]
struct Planner {
    routes: Mutex<usize>,
    notes: Mutex<Vec<String>>,
    screens: Mutex<Vec<String>>,
}
#[async_trait]
impl Brain for Planner {
    async fn route(&self, _: &Session<'_>, _: &str, _: &PlanningContext) -> Result<(Lane, bool)> {
        *self.routes.lock().unwrap() += 1;
        Ok((Lane::DesktopReflex, true))
    }
    async fn plan(
        &self,
        _: &Session<'_>,
        _: &str,
        _: &Frame,
        _: &PlanningContext,
    ) -> Result<Vec<Step>> {
        unreachable!()
    }
    async fn next_move(
        &self,
        _: &Session<'_>,
        _: &str,
        _: &[String],
        frame: Option<&Frame>,
        planning: &PlanningContext,
    ) -> Result<AgentMove> {
        self.notes
            .lock()
            .unwrap()
            .push(planning.tenant_notes.clone());
        if let Some(f) = frame {
            self.screens.lock().unwrap().push(f.all_text());
        }
        Ok(AgentMove::Done {
            answer: "Done".into(),
        })
    }
    async fn choose(
        &self,
        _: &Session<'_>,
        f: &Frame,
        _: &Step,
        _: Option<&str>,
        _: bool,
    ) -> Result<Pick> {
        self.screens.lock().unwrap().push(f.all_text());
        anyhow::bail!("Not used")
    }
}

struct Lab {
    rt: Runtime,
    brain: Arc<Planner>,
    device: Arc<Clinic>,
    _dir: tempfile::TempDir,
}
impl Lab {
    async fn run(&self, goal: &str, origin: Origin) -> Result<serde_json::Value> {
        // Each request needs its own id.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.rt.run(format!("t{id}"), goal.into(), origin).await
    }
    fn saw_patient_text(&self) -> bool {
        self.brain
            .screens
            .lock()
            .unwrap()
            .iter()
            .any(|s| s.contains(PATIENT))
    }
}
fn open(clinic: Clinic, tenant: Option<TenantSettings>) -> Lab {
    // Never start the MCP servers this computer lists.
    reflexdesk::sources::use_none();
    let dir = tempfile::tempdir().unwrap();
    let brain = Arc::new(Planner::default());
    let device = Arc::new(clinic);
    let rt = Runtime::new(
        dir.path().into(),
        device.clone(),
        Keys::default(),
        Prefs {
            screen: true,
            pixels: false,
            reflex: false,
            ..Prefs::default()
        },
        brain.clone(),
        Arc::new(|_, _| {}),
    )
    .unwrap();
    *rt.mode.lock().unwrap() = Mode::Drive;
    rt.set_tenant(tenant.map(Arc::new));
    Lab {
        rt,
        brain,
        device,
        _dir: dir,
    }
}
fn tenant(patient_text: bool, notes: &str) -> TenantSettings {
    let mut t = TenantSettings::safe("myra-dental");
    t.permissions.patient_text = patient_text;
    t.notes = notes.into();
    t
}
fn gated() -> Option<TenantSettings> {
    Some(tenant(false, ""))
}
fn whatsapp_web() -> Clinic {
    clinic(
        "Google Chrome",
        "(2) WhatsApp",
        Page::Same("https://web.whatsapp.com/"),
    )
}
fn notes_app() -> Clinic {
    clinic("Notes", "Weekly", Page::Missing)
}
fn withheld<T>(result: &Result<T>) -> bool {
    result
        .as_ref()
        .is_err_and(|e| e.to_string().contains(WITHHELD))
}
const DRAFT: &str = "Draft a WhatsApp message to Ayşe about her appointment";
const WORK: &str = "Mark the overdue lead as contacted";

#[tokio::test]
async fn patient_text_off_withholds_and_refuses() {
    for c in [
        whatsapp_web(),
        // The title names nothing; the address gives it away.
        clinic(
            "Google Chrome",
            "Leads",
            Page::Same("https://myra.kommo.com/leads/detail/42"),
        ),
        clinic(
            "Safari",
            "Deals",
            Page::Same("https://clinic.amocrm.ru/leads"),
        ),
        clinic(
            "Safari",
            "Deals",
            Page::Same("https://clinic.amocrm.com/leads"),
        ),
        clinic("Safari", "Chat", Page::Same("https://wa.me/905551112233")),
        clinic(
            "Safari",
            "Chat",
            Page::Same("https://api.whatsapp.com/send?phone=90555"),
        ),
        clinic("Safari", "Deal 42 | Kommo", Page::Missing),
        clinic("WhatsApp", "Chats", Page::Missing),
        // An address that cannot be read, or belongs to another window, fails closed.
        clinic("Google Chrome", "Inbox", Page::Missing),
        clinic("Google Chrome", "Inbox", Page::Fails),
        clinic(
            "Google Chrome",
            "Inbox",
            Page::Other("https://example.com/"),
        ),
        clinic("Google Chrome", "Inbox", Page::Same("about:blank")),
    ] {
        let name = format!("{} {}", c.app, c.title);
        let lab = open(c, gated());
        assert!(withheld(&lab.rt.observe(false).await), "{name}");
        // Desktop work and screen questions stop, as on a private window.
        for origin in [Origin::Local, Origin::Voice, Origin::Mcp] {
            assert!(withheld(&lab.run(WORK, origin).await), "{name} {origin:?}");
        }
        assert!(
            withheld(&lab.rt.inspect("What does this window say?").await),
            "{name}"
        );
        assert!(!lab.saw_patient_text(), "{name}");
    }

    let lab = open(whatsapp_web(), gated());
    for origin in [Origin::Local, Origin::Voice, Origin::Mcp] {
        let refused = lab.run(DRAFT, origin).await.unwrap_err();
        assert_eq!(refused.to_string(), NO_PATIENT_TEXT);
    }
    assert_eq!(*lab.brain.routes.lock().unwrap(), 0);
    let permissions = lab.rt.tenant().unwrap().permissions.clone();
    for ask in [
        "Send this to Ayşe on WhatsApp",
        "whatsapp'tan Ayşe'ye mesaj yaz",
        "Ayşe'ye WhatsApp'a bir not at",
        "WhatsApp'tan hatırlatmayı ilet",
        "Reply to the last whatsapp chat",
        "tell Ayşe on WA that we moved her slot",
        "notify the patient via whats app",
        "ping Mehmet on whatsapp",
        "contact the lead over WhatsApp",
    ] {
        assert_eq!(permissions.refusal(ask), Some(NO_PATIENT_TEXT), "{ask}");
    }
    assert_eq!(permissions.refusal("Open the calendar"), None);

    // A plain app beside the gate still reaches the model.
    let lab = open(notes_app(), gated());
    assert!(lab
        .rt
        .observe(false)
        .await
        .unwrap()
        .all_text()
        .contains(PATIENT));
    // So does a browser page whose address is readable and elsewhere.
    let lab = open(
        clinic(
            "Google Chrome",
            "Docs",
            Page::Same("https://docs.example.com/"),
        ),
        gated(),
    );
    assert!(lab.rt.observe(false).await.is_ok());
}

#[tokio::test]
async fn display_read_checks_that_display_page() {
    // The front browser page is harmless; the second display shows Kommo.
    let mut c = clinic(
        "Google Chrome",
        "Leads",
        Page::Same("https://docs.example.com/"),
    );
    c.display_page = Some(Page::Same("https://myra.kommo.com/leads"));
    let lab = open(c, gated());
    let read = lab.rt.inspect("What is on the secondary display?").await;
    assert!(withheld(&read), "{:?}", read.err());
    assert_eq!(lab.device.displays_read.lock().unwrap().as_slice(), [2]);
}

#[tokio::test]
async fn titles_and_link_labels_withheld() {
    // The screen list names apps only, never window titles.
    let lab = open(
        clinic(
            "Google Chrome",
            PATIENT,
            Page::Same("https://web.whatsapp.com/"),
        ),
        gated(),
    );
    let screens = lab.rt.inspect("What is on each screen?").await.unwrap();
    let answer = screens["answer"].as_str().unwrap();
    assert!(
        answer.contains("Google Chrome") && !answer.contains("Ayşe"),
        "{answer}"
    );
    // A chat page's link labels never reach the link classifier.
    let lab = open(
        clinic(
            "Google Chrome",
            "Leads",
            Page::Same("https://myra.kommo.com/leads"),
        ),
        gated(),
    );
    let opened = lab
        .run(
            "Open all the links on this page in separate tabs",
            Origin::Local,
        )
        .await;
    assert!(withheld(&opened), "{:?}", opened.err());
    assert!(!lab.saw_patient_text());
}

#[tokio::test]
async fn patient_text_on_passes() {
    let lab = open(whatsapp_web(), Some(tenant(true, "")));
    let frame = lab.rt.observe(false).await.unwrap();
    assert!(frame.all_text().contains(PATIENT));
    assert!(lab
        .rt
        .tenant()
        .unwrap()
        .permissions
        .refusal(DRAFT)
        .is_none());
    let _ = lab.run(DRAFT, Origin::Local).await;
    assert!(*lab.brain.routes.lock().unwrap() > 0);
}

#[tokio::test]
async fn plain_build_unchanged() {
    let lab = open(clinic("Google Chrome", "Inbox", Page::Fails), None);
    assert!(lab.rt.tenant().is_none());
    let frame = lab.rt.observe(false).await.unwrap();
    assert!(frame.all_text().contains(PATIENT));
    let lab = open(whatsapp_web(), None);
    assert!(lab.rt.observe(false).await.is_ok());
    let _ = lab.run(DRAFT, Origin::Local).await;
    assert!(*lab.brain.routes.lock().unwrap() > 0);
    assert_eq!(lab.brain.notes.lock().unwrap().as_slice(), [""]);
}

#[tokio::test]
async fn notes_reach_planner_context() {
    let notes = "Kommo is in the browser at myra.kommo.com";
    let lab = open(notes_app(), Some(tenant(false, notes)));
    let _ = lab.run(WORK, Origin::Local).await;
    assert_eq!(lab.brain.notes.lock().unwrap().as_slice(), [notes]);
    // A long note is cut before it reaches the planner.
    let long = "x".repeat(NOTES_LIMIT + 500);
    let lab = open(notes_app(), Some(tenant(false, &long)));
    let _ = lab.run(WORK, Origin::Local).await;
    assert_eq!(
        lab.brain.notes.lock().unwrap()[0].chars().count(),
        NOTES_LIMIT
    );
}

#[tokio::test]
async fn refresh_replaces_the_settings_in_use() {
    use axum::{routing::get, Router};
    let document = Arc::new(Mutex::new(String::new()));
    let serve = document.clone();
    let app = Router::new().route(
        "/v1/tenants/myra-dental/settings",
        get(move || {
            let body = serve.lock().unwrap().clone();
            async move { body }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let set = |patient_text: bool| {
        *document.lock().unwrap() = serde_json::json!({
            "schema_version": 1, "tenant": "myra-dental", "issued_at": "now",
            "permissions": {"patient_text": patient_text}
        })
        .to_string();
    };

    let dir = tempfile::tempdir().unwrap();
    let t = Tenant::new("myra-dental", &url, dir.path().into(), || {
        Some("tok".into())
    });
    let lab = open(whatsapp_web(), None);
    // As the shell starts: the cache or safe defaults first.
    lab.rt.set_tenant(Some(t.current().0));
    assert!(withheld(&lab.rt.observe(false).await));
    set(true);
    lab.rt.refresh_tenant(&t).await;
    assert!(lab.rt.observe(false).await.is_ok());
    set(false);
    lab.rt.refresh_tenant(&t).await;
    assert!(withheld(&lab.rt.observe(false).await));
}
