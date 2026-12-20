//! Typed chat and the installed source tools. The answer lane is offered
//! the read-only ones and calls them through `Sources::call`; a write tool
//! stays with voice. A local OpenAI-compatible execution model records
//! every prompt. Its own test binary: the source registry is process-wide.
use anyhow::Result;
use axum::{extract::State, routing::post, Json, Router};
use futures_util::future::BoxFuture;
use reflexdesk::{
    engine::*,
    model::Origin,
    settings::{Keys, Prefs, Protocol, Vessel},
    sources::{self, Ask, Source, SourceTool},
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, OnceLock};

const LEADS: &str =
    r#"{"leads":[{"name":"Ayla Demir","late":"2 days","link":"https://panel.example/leads/41"}]}"#;

/// Every prompt the execution model was sent, in order.
type Prompts = Arc<Mutex<Vec<String>>>;

/// The execution model. Offered tools, it picks `panel_leads`, or what a
/// word in the request asks for; otherwise it repeats the lead it was
/// shown, or says it has none.
async fn executor(State(prompts): State<Prompts>, Json(body): Json<Value>) -> Json<Value> {
    let prompt = body["messages"].to_string();
    prompts.lock().unwrap().push(prompt.clone());
    let offered = prompt.contains("read-only tools");
    let content = if offered && prompt.contains("Mark lead 41 as won") {
        // A model that names a write tool it was not offered.
        json!({"tool":"panel_update_lead","arguments":{}}).to_string()
    } else if offered && prompt.contains("CASE") {
        json!({"tool":"Panel_Leads","arguments":{}}).to_string()
    } else if offered && prompt.contains("BADJSON") {
        "panel_leads, I think".into()
    } else if offered && prompt.contains("BADARGS") {
        json!({"tool":"panel_leads","arguments":{"limit":"many"}}).to_string()
    } else if offered && !prompt.contains("Ayla Demir") {
        json!({"tool":"panel_leads","arguments":{}}).to_string()
    } else if prompt.contains("do not state any lead or panel data") {
        "I cannot see your leads right now.".into()
    } else if prompt.contains("Ayla Demir") {
        "Ayla Demir is 2 days late: https://panel.example/leads/41".into()
    } else {
        "I have no lead list here.".into()
    };
    Json(
        json!({"choices":[{"message":{"role":"assistant","content":content},"finish_reason":"stop"}]}),
    )
}

async fn model() -> (Prompts, String) {
    static SHARED: OnceLock<(Prompts, String)> = OnceLock::new();
    if let Some(shared) = SHARED.get() {
        return shared.clone();
    }
    // Never start the MCP servers this computer lists.
    sources::use_none();
    let prompts = Prompts::default();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let app = Router::new()
        .route("/v1/chat/completions", post(executor))
        .with_state(prompts.clone());
    // The model outlives each test's own runtime.
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async move {
                let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                axum::serve(listener, app).await.unwrap();
            })
    });
    let profile = tempfile::tempdir().unwrap().keep();
    std::env::set_var("HOVER_DATA_DIR", &profile);
    SHARED.get_or_init(|| (prompts, base)).clone()
}

/// The panel: one read-only tool and one write tool. Records each call
/// and gives `answer`.
struct Panel {
    tools: Vec<SourceTool>,
    calls: Arc<Mutex<Vec<String>>>,
    answer: Value,
}
impl Panel {
    fn new(calls: &Arc<Mutex<Vec<String>>>) -> Self {
        Self::answering(calls, serde_json::from_str(LEADS).unwrap())
    }
    fn answering(calls: &Arc<Mutex<Vec<String>>>, answer: Value) -> Self {
        let tool = |name: &str, read_only: bool| SourceTool {
            name: name.into(),
            description: format!("{name} in the panel"),
            schema: json!({"type":"object","properties":{
                "limit":{"type":"integer","minimum":1,"maximum":50}}}),
            irreversible: !read_only,
            read_only,
        };
        Self {
            tools: vec![tool("panel_leads", true), tool("panel_update_lead", false)],
            calls: Arc::clone(calls),
            answer,
        }
    }
    fn writes_only(calls: &Arc<Mutex<Vec<String>>>) -> Self {
        let mut panel = Self::new(calls);
        panel.tools.retain(|t| !t.read_only);
        panel
    }
}
impl Source for Panel {
    fn name(&self) -> &str {
        "panel"
    }
    fn tools(&self) -> &[SourceTool] {
        &self.tools
    }
    fn ask(&self, tool: &str, _: &Value) -> Ask {
        Ask {
            label: format!("Run {tool}"),
            details: String::new(),
        }
    }
    fn call<'a>(&'a self, tool: &'a str, _: Value) -> BoxFuture<'a, Result<Value>> {
        self.calls.lock().unwrap().push(tool.into());
        let answer = self.answer.clone();
        Box::pin(async move {
            // A null answer stands for a call that broke on the way.
            anyhow::ensure!(!answer.is_null(), "connection reset: {SERVER_TEXT}");
            Ok(answer)
        })
    }
}

/// One typed request in a tenant build, from an empty profile, with
/// `remote` as the tenant's sources. Returns the reply and the prompts it caused.
async fn typed(remote: Vec<Arc<dyn Source>>, goal: &str) -> (Value, Vec<String>) {
    typed_in(true, remote, goal).await
}

/// `typed`, in a tenant build or a plain one.
async fn typed_in(tenant: bool, remote: Vec<Arc<dyn Source>>, goal: &str) -> (Value, Vec<String>) {
    // The registry and the model are shared: one request at a time.
    static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = SERIAL.lock().await;
    let (prompts, base) = model().await;
    sources::use_remote(remote);
    prompts.lock().unwrap().clear();
    let dir = tempfile::tempdir().unwrap();
    let prefs = Prefs {
        vessel: Vessel::Local,
        local_url: format!("{base}/v1"),
        local_model: "fixture".into(),
        local_protocol: Protocol::Chat,
        screen: false,
        ..Default::default()
    };
    let rt = Runtime::new(
        dir.path().into(),
        Arc::new(reflexdesk::platform::Native),
        Keys::default(),
        prefs,
        Arc::new(Network),
        Arc::new(|_, _| {}),
    )
    .unwrap();
    if tenant {
        rt.set_tenant(Some(Arc::new(reflexdesk::tenant::TenantSettings::safe(
            "t",
        ))));
    }
    let reply = rt
        .run("t1".into(), goal.into(), Origin::Local)
        .await
        .unwrap();
    let sent = prompts.lock().unwrap().clone();
    (reply, sent)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn typed_planner_sees_read_only_source_tools() {
    let calls = Arc::new(Mutex::new(vec![]));
    let (_, prompts) = typed(
        vec![Arc::new(Panel::new(&calls))],
        "Which of my leads are late?",
    )
    .await;
    let offer = prompts.first().expect("the model was asked");
    assert!(offer.contains("panel_leads"), "{offer}");
    assert!(!prompts.iter().any(|p| p.contains("panel_update_lead")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_typed_question_answers_from_a_read_only_source_call() {
    let calls = Arc::new(Mutex::new(vec![]));
    let (reply, prompts) = typed(
        vec![Arc::new(Panel::new(&calls))],
        "Which of my leads are late?",
    )
    .await;
    assert_eq!(*calls.lock().unwrap(), ["panel_leads"]);
    assert_eq!(prompts.len(), 2, "one tool choice, one answer");
    let answer = reply["answer"].as_str().unwrap();
    assert!(answer.contains("Ayla Demir"), "{answer}");
    assert!(
        answer.contains("https://panel.example/leads/41"),
        "{answer}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_sources_a_typed_answer_is_one_plain_model_call() {
    let (reply, prompts) = typed(vec![], "Which of my leads are late?").await;
    assert_eq!(prompts.len(), 1);
    assert!(!prompts[0].contains("tool"), "{}", prompts[0]);
    assert_eq!(reply["answer"], "I have no lead list here.");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plain_sohi_typed_chat_never_offers_or_calls_a_source() {
    let calls = Arc::new(Mutex::new(vec![]));
    let (_, prompts) = typed_in(
        false,
        vec![Arc::new(Panel::new(&calls))],
        "Which of my leads are late?",
    )
    .await;
    assert!(calls.lock().unwrap().is_empty());
    assert_eq!(prompts.len(), 1, "one plain model call");
    assert!(!prompts[0].contains("panel_leads"), "{}", prompts[0]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_write_tool_the_model_names_is_never_called_from_typed_chat() {
    let calls = Arc::new(Mutex::new(vec![]));
    let (reply, prompts) = typed(vec![Arc::new(Panel::new(&calls))], "Mark lead 41 as won?").await;
    assert!(calls.lock().unwrap().is_empty());
    assert_eq!(prompts.len(), 2, "the pick is ignored and the answer asked");
    assert!(!prompts.iter().any(|p| p.contains("panel_update_lead")));
    assert_eq!(reply["answer"], "I have no lead list here.");
}

/// What a remote panel source answers when its sign-in has expired.
const EXPIRED: &str = r#"{"error":true,"sign_in":true,"message":"Not done: the sign-in to panel has expired. Ask the user to sign in again from the console (Connections)."}"#;
/// Server-made text a reply and a prompt must never carry.
const SERVER_TEXT: &str = "patient Zeynep Kaya, token sk-live-7f3a9c2e1b";

/// The reply for a failed read: the model's answer, told the read failed,
/// with the fixed note under it.
fn failed(prompts: &[String], reply: &Value, note: &str) {
    assert_eq!(prompts.len(), 2, "the answer is still asked");
    assert!(
        prompts[1].contains("panel_leads could not be read; do not state any lead or panel data"),
        "{}",
        prompts[1]
    );
    assert_eq!(
        reply["answer"],
        format!("I cannot see your leads right now.\n\n{note}")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_expired_sign_in_answers_with_the_fixed_sentence_under_it() {
    let calls = Arc::new(Mutex::new(vec![]));
    let panel = Panel::answering(&calls, serde_json::from_str(EXPIRED).unwrap());
    let (reply, prompts) = typed(vec![Arc::new(panel)], "Which of my leads are late?").await;
    assert_eq!(*calls.lock().unwrap(), ["panel_leads"]);
    failed(
        &prompts,
        &reply,
        "Sign in to panel again from the tenant row in settings.",
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pick_that_is_not_json_says_the_panel_was_not_checked() {
    let calls = Arc::new(Mutex::new(vec![]));
    let (reply, _) = typed(
        vec![Arc::new(Panel::new(&calls))],
        "BADJSON: which of my leads are late?",
    )
    .await;
    assert!(calls.lock().unwrap().is_empty());
    let answer = reply["answer"].as_str().unwrap();
    assert!(
        answer.ends_with("I could not check panel just now."),
        "{answer}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_arguments_give_a_visible_note_and_no_evidence() {
    let calls = Arc::new(Mutex::new(vec![]));
    let (reply, prompts) = typed(
        vec![Arc::new(Panel::new(&calls))],
        "BADARGS: which of my leads are late?",
    )
    .await;
    assert!(calls.lock().unwrap().is_empty());
    failed(
        &prompts,
        &reply,
        "Could not read panel_leads: Unsupported tool option.",
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_read_says_it_is_not_sure_the_panel_answered() {
    let calls = Arc::new(Mutex::new(vec![]));
    let lost = json!({"done":"unknown","message":"panel gave no answer in time. It may have done it; it was not sent again."});
    let panel = Panel::answering(&calls, lost);
    let (reply, prompts) = typed(vec![Arc::new(panel)], "Which of my leads are late?").await;
    failed(
        &prompts,
        &reply,
        "Could not read panel_leads: not sure it answered. It was not asked again.",
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_error_message_never_reaches_the_reply_or_a_prompt() {
    let calls = Arc::new(Mutex::new(vec![]));
    let error = json!({"error":true,"message":SERVER_TEXT});
    let panel = Panel::answering(&calls, error);
    let (reply, prompts) = typed(vec![Arc::new(panel)], "Which of my leads are late?").await;
    failed(&prompts, &reply, "Could not read panel_leads: it refused.");
    assert!(!prompts
        .iter()
        .any(|p| p.contains("Zeynep") || p.contains("sk-live")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_broken_call_never_shows_its_error_text() {
    let calls = Arc::new(Mutex::new(vec![]));
    let panel = Panel::answering(&calls, Value::Null);
    let (reply, prompts) = typed(vec![Arc::new(panel)], "Which of my leads are late?").await;
    failed(
        &prompts,
        &reply,
        "Could not read panel_leads: it did not answer.",
    );
    assert!(!prompts
        .iter()
        .any(|p| p.contains("Zeynep") || p.contains("sk-live")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_data_field_named_done_is_data() {
    let calls = Arc::new(Mutex::new(vec![]));
    let data = json!({"done":false,"message":"Ayla Demir is waiting","link":"https://panel.example/leads/41"});
    let panel = Panel::answering(&calls, data);
    let (reply, _) = typed(vec![Arc::new(panel)], "Which of my leads are late?").await;
    let answer = reply["answer"].as_str().unwrap();
    assert!(answer.starts_with("Ayla Demir"), "{answer}");
    assert!(!answer.contains("Could not read"), "{answer}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_name_in_another_case_is_not_run() {
    let calls = Arc::new(Mutex::new(vec![]));
    let (_, prompts) = typed(
        vec![Arc::new(Panel::new(&calls))],
        "CASE: which of my leads are late?",
    )
    .await;
    assert!(calls.lock().unwrap().is_empty());
    assert_eq!(prompts.len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_write_tools_give_one_plain_model_call() {
    let calls = Arc::new(Mutex::new(vec![]));
    let panel = Panel::writes_only(&calls);
    let (reply, prompts) = typed(vec![Arc::new(panel)], "Which of my leads are late?").await;
    assert!(calls.lock().unwrap().is_empty());
    assert_eq!(prompts.len(), 1);
    assert!(!prompts[0].contains("panel_"), "{}", prompts[0]);
    assert_eq!(reply["answer"], "I have no lead list here.");
}
