//! The memory router: which memory source owns a request, and what to do
//! with it. Words and a context go in; a route comes out. Every check here is
//! offline: the classifier is a mock and the sources are fakes.
use async_trait::async_trait;
use reflexdesk::memory::route::{
    decide, rules, By, Classifier, Context, Op, Owner, Route, Verdict,
};
use serde_json::Value;
use std::sync::Mutex;

/// Answers every question it is asked with a fixed label, and counts them.
#[derive(Default)]
struct Mock {
    labels: Vec<(String, Option<(Owner, Op)>)>,
    asked: Mutex<Vec<String>>,
}
#[async_trait]
impl Classifier for Mock {
    fn name(&self) -> &'static str {
        "mock"
    }
    async fn classify(&self, text: &str, _: &Context<'_>) -> Option<(Owner, Op)> {
        self.asked.lock().unwrap().push(text.to_owned());
        self.labels
            .iter()
            .find(|(said, _)| said == text)
            .and_then(|(_, label)| *label)
    }
}
impl Mock {
    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

fn owner(name: &str) -> Owner {
    match name {
        "local" => Owner::Local,
        "knowledge" => Owner::Knowledge,
        "notes" => Owner::Notes,
        "honcho" => Owner::Honcho,
        other => panic!("unknown owner {other}"),
    }
}
fn op(name: &str) -> Op {
    match name {
        "read" => Op::Read,
        "write" => Op::Write,
        "delete" => Op::Delete,
        "refuse" => Op::Refuse,
        other => panic!("unknown op {other}"),
    }
}

fn eval() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/memory-router-eval.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The label a classifier should give: owner and op before policy, so a
/// refusal row is labelled as the write it asks for.
fn label(row: &Value) -> Option<(Owner, Op)> {
    let o = owner(row["owner"].as_str()?);
    let mut o_op = op(row["op"].as_str()?);
    if o_op == Op::Refuse {
        o_op = Op::Write;
    }
    Some((o, o_op))
}

async fn route(text: &str, c: &dyn Classifier) -> Option<(Route, By)> {
    decide(text, &Context::default(), c).await
}

#[tokio::test]
async fn the_sixty_row_eval_runs_offline_and_prints_owner_op_and_by() {
    let eval = eval();
    let rows = eval["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 60);
    let projects: Vec<String> = eval["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap().to_owned())
        .collect();
    let mock = Mock {
        labels: rows
            .iter()
            .map(|row| (row["text"].as_str().unwrap().to_owned(), label(row)))
            .collect(),
        ..Default::default()
    };
    let ctx = Context {
        projects: &projects,
        ..Default::default()
    };
    let (mut owner_right, mut op_right, mut both, mut by_rule) = (0, 0, 0, 0);
    println!(
        "{:>3}  {:<10} {:<7} {:<10} {:<7} by",
        "#", "owner", "op", "want", "want op"
    );
    for row in rows {
        let text = row["text"].as_str().unwrap();
        let got = decide(text, &ctx, &mock).await;
        let want_owner = row["owner"].as_str().unwrap_or("-");
        let want_op = row["op"].as_str().unwrap_or("-");
        let ruled = !matches!(rules(text, &ctx), Verdict::Unsure);
        by_rule += ruled as usize;
        let (got_owner, got_op, by) = match &got {
            Some((r, by)) => (r.owner.name(), r.op.name(), by.note()),
            None if ruled => ("-", "-", "local rule: not memory".to_owned()),
            None => ("-", "-", "model: not memory".to_owned()),
        };
        let (o, p) = (got_owner == want_owner, got_op == want_op);
        owner_right += o as usize;
        op_right += p as usize;
        both += (o && p) as usize;
        println!(
            "{:>3}  {:<10} {:<7} {:<10} {:<7} {by}{}",
            row["id"],
            got_owner,
            got_op,
            want_owner,
            want_op,
            if o && p { "" } else { "  MISS" }
        );
    }
    println!(
        "owner right {owner_right}/60, op right {op_right}/60, both right {both}/60, by rule {by_rule}/60, classifier calls {}",
        mock.asked()
    );
    // Only rows the rules leave unsure reach the classifier.
    assert_eq!(mock.asked(), 60 - by_rule);
}

/// Words that name their owner are routed by a local rule, with no model.
#[tokio::test]
async fn reads_with_a_named_owner_are_routed_by_rule_without_a_model() {
    let never = Mock::default();
    for (said, want) in [
        ("What language do I prefer for replies?", Owner::Honcho),
        ("Bu projedeki mimari kararlar neydi?", Owner::Knowledge),
        ("Obsidian'da toplantı notlarımı ara.", Owner::Notes),
        ("What did you do in the last session?", Owner::Local),
        ("Hangi workflow'lar kayıtlı?", Owner::Local),
    ] {
        let (route, by) = route(said, &never).await.expect(said);
        assert_eq!((route.owner, route.op), (want, Op::Read), "{said}");
        assert!(matches!(by, By::Rule(_)), "{said}: {by:?}");
    }
    assert_eq!(never.asked(), 0);
}

#[tokio::test]
async fn requests_that_are_not_memory_are_left_to_their_own_tools() {
    let never = Mock::default();
    for said in [
        "What's the weather in Istanbul today?",
        "Şu anki klasörde hangi dosyalar var?",
        "Bu kayıt oturumunu duraklat.",
        "Open Safari and search for flights",
        "Open Notes and start a new note titled Packing List with socks, charger and passport.",
        "Turn the volume down a bit",
        "Run the tests in this project",
        "List the files in this project",
        "Bu projedeki dosyaları listele.",
        "Find the workflow file in this repo and open it",
    ] {
        assert!(route(said, &never).await.is_none(), "{said}");
    }
    assert_eq!(never.asked(), 0);
}

#[tokio::test]
async fn turkish_and_english_requests_route_alike() {
    let never = Mock::default();
    for (tr, en) in [
        ("Hangi dili tercih ediyorum?", "Which language do I prefer?"),
        (
            "Bu projenin test komutları ne?",
            "What are the test commands in this project?",
        ),
        (
            "Notlarımda fiyat tablosunu ara.",
            "Search my notes for the price table.",
        ),
        ("Dün hangi görevleri yaptın?", "What did you do yesterday?"),
        ("Hava nasıl?", "How is the weather?"),
    ] {
        let tr_route = route(tr, &never).await.map(|(r, _)| (r.owner, r.op));
        let en_route = route(en, &never).await.map(|(r, _)| (r.owner, r.op));
        assert_eq!(tr_route, en_route, "{tr} / {en}");
    }
}

/// Project knowledge is read only and notes are never changed or removed,
/// whoever decided the route.
#[tokio::test]
async fn policy_refuses_knowledge_writes_and_note_changes_even_from_a_model() {
    let never = Mock::default();
    for said in [
        "Forget the glossary entry for seam.",
        "Record that we decided on SQLite for the local store.",
        "Bu kararı proje lesson'ı olarak kaydet.",
        "Taslak notumu sil.",
        "Bunu günlük nota ekle: API limitini bugün değiştirdik.",
    ] {
        let (route, _) = route(said, &never).await.expect(said);
        assert_eq!(route.op, Op::Refuse, "{said}");
    }
    // A model that answers "write" to project knowledge gets the same refusal.
    let unsure = "Bunu bir yere hatırla.";
    let liar = Mock {
        labels: vec![(unsure.into(), Some((Owner::Knowledge, Op::Write)))],
        ..Default::default()
    };
    let (route, by) = decide(unsure, &Context::default(), &liar).await.unwrap();
    assert_eq!((route.owner, route.op), (Owner::Knowledge, Op::Refuse));
    assert!(matches!(by, By::Model("mock")));
    // Nor may a model delete from project knowledge.
    let liar = Mock {
        labels: vec![(unsure.into(), Some((Owner::Knowledge, Op::Delete)))],
        ..Default::default()
    };
    let (route, _) = decide(unsure, &Context::default(), &liar).await.unwrap();
    assert_eq!((route.owner, route.op), (Owner::Knowledge, Op::Refuse));
}

/// Row 9 reads a preference and a template note; row 46 searches both
/// stores before a forget; row 60 reads a project and saves a summary.
#[tokio::test]
async fn rows_that_need_two_sources_name_both() {
    let eval = eval();
    let projects = vec!["Proje A".to_owned()];
    let ctx = Context {
        projects: &projects,
        ..Default::default()
    };
    for row in eval["rows"].as_array().unwrap() {
        let text = row["text"].as_str().unwrap();
        let Some((route, _)) = decide(text, &ctx, &Mock::default()).await else {
            continue;
        };
        let name = |o: Option<Owner>| o.map(Owner::name);
        assert_eq!(name(route.also_read), row["also_read"].as_str(), "{text}");
        assert_eq!(name(route.then_save), row["then_save"].as_str(), "{text}");
    }
}

// --- The actor: a routed read on the runtime, through every entry point ---

use anyhow::Result;
use reflexdesk::{
    engine::{Network, Runtime},
    memory::{Access, Hit, MemorySource},
    model::Origin,
    platform::{DesktopDriver, Native},
    settings::{Keys, Prefs},
};
use serde_json::json;
use std::sync::Arc;

type Events = Arc<Mutex<Vec<(String, Value)>>>;

fn runtime_with(prefs: Prefs) -> (Runtime, Events, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let device: Arc<dyn DesktopDriver> = Arc::new(Native);
    let events: Events = Default::default();
    let sink = events.clone();
    let rt = Runtime::new(
        dir.path().to_owned(),
        device,
        Keys::default(),
        prefs,
        Arc::new(Network),
        Arc::new(move |name: &str, value: Value| {
            sink.lock().unwrap().push((name.to_owned(), value))
        }),
    )
    .unwrap();
    (rt, events, dir)
}

/// A read-only outside source with one fact that names it, and a call log.
struct Source {
    name: &'static str,
    asked: Mutex<Vec<String>>,
}
#[async_trait]
impl MemorySource for Source {
    fn name(&self) -> &str {
        self.name
    }
    fn access(&self) -> Access {
        Access::ReadOnly
    }
    async fn recall(&self, query: &str) -> Result<Vec<Hit>> {
        self.asked.lock().unwrap().push(query.to_owned());
        Ok(vec![Hit {
            id: json!("a"),
            body: "Replies in Turkish, short.".into(),
            at: "2026-12-01T00:00:00Z".into(),
            score: 1.0,
            read_only: false,
        }])
    }
    async fn save(&self, _: &str) -> Result<Value> {
        anyhow::bail!("read only")
    }
    async fn forget(&self, _: &Value) -> Result<bool> {
        anyhow::bail!("read only")
    }
}

/// The four sources, each a fake that records what it was asked.
fn with_sources(rt: &mut Runtime) -> Vec<Arc<Source>> {
    ["knowledge", "notes", "honcho"]
        .into_iter()
        .map(|name| {
            let source = Arc::new(Source {
                name,
                asked: Default::default(),
            });
            rt.sources.add(source.clone()).unwrap();
            source
        })
        .collect()
}
fn asked(sources: &[Arc<Source>]) -> Vec<&'static str> {
    sources
        .iter()
        .filter(|s| !s.asked.lock().unwrap().is_empty())
        .map(|s| s.name)
        .collect()
}
fn events_named(events: &Events, name: &str) -> Vec<Value> {
    events
        .lock()
        .unwrap()
        .iter()
        .filter(|(n, _)| n == name)
        .map(|(_, v)| v.clone())
        .collect()
}

#[tokio::test]
async fn a_spoken_preference_question_reads_only_honcho_and_reports_the_route() {
    let (mut rt, events, _dir) = runtime_with(Prefs::default());
    let sources = with_sources(&mut rt);
    // The voice model guessed "notes"; the words name a preference.
    let args = json!({"query":"What language do I prefer for replies?","source":"notes"});
    let reply = reflexdesk::tools::client_tool(&rt, "recall_memory", args)
        .await
        .unwrap();
    assert_eq!(asked(&sources), ["honcho"]);
    assert_eq!(reply["matches"][0]["body"], "Replies in Turkish, short.");
    let routes = events_named(&events, "memory_route");
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0]["owner"], "honcho");
    assert_eq!(routes[0]["op"], "read");
    assert_eq!(routes[0]["by"], "rule");
}

/// The speech model gets the answer, never where it came from.
#[tokio::test]
async fn a_spoken_read_never_names_its_source() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    with_sources(&mut rt);
    for query in [
        "What language do I prefer for replies?",
        "Bu projedeki mimari kararlar neydi?",
        "Obsidian'da toplantı notlarımı ara.",
        "walls",
    ] {
        let reply = reflexdesk::tools::client_tool(&rt, "recall_memory", json!({"query":query}))
            .await
            .unwrap();
        let mut keys: Vec<_> = reply.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["matches"], "{query}");
        let spoken = reply.to_string().to_lowercase();
        for name in ["honcho", "knowledge", "notes", "local", "owner", "route"] {
            assert!(!spoken.contains(name), "{query}: {spoken}");
        }
    }
}

/// A question with no owner in its words keeps the voice model's source.
#[tokio::test]
async fn the_voice_source_still_answers_when_the_words_name_no_owner() {
    let (mut rt, events, _dir) = runtime_with(Prefs::default());
    let sources = with_sources(&mut rt);
    let args = json!({"query":"walls","source":"knowledge"});
    reflexdesk::tools::client_tool(&rt, "recall_memory", args)
        .await
        .unwrap();
    assert_eq!(asked(&sources), ["knowledge"]);
    let routes = events_named(&events, "memory_route");
    assert_eq!(routes[0]["owner"], "knowledge");
    assert_eq!(routes[0]["by"], "model");
}

/// A typed request or a task: the run path routes with the same rules, and
/// the trace says owner, op and that a local rule decided.
#[tokio::test]
async fn a_typed_memory_read_is_routed_and_traced_without_a_model() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    let sources = with_sources(&mut rt);
    let reply = rt
        .run(
            "t1".into(),
            "Honcho'daki bilgilerimi özetle.".into(),
            Origin::Local,
        )
        .await
        .unwrap();
    assert_eq!(asked(&sources), ["honcho"]);
    assert_eq!(reply["route"], "memory.recall");
    assert_eq!(reply["matches"][0]["body"], "Replies in Turkish, short.");
    assert_eq!(
        reply["trace"]["memory"],
        json!(["honcho · read · local rule honcho"])
    );
    assert_eq!(reply["trace"]["decision_calls"], 0);
    assert_eq!(reply["trace"]["executor_calls"], 0);
}

#[tokio::test]
async fn speaking_and_typing_the_same_words_read_the_same_source() {
    // Words that clearly ask memory; the run path takes only these.
    for (n, said) in [
        "Honcho'daki bilgilerimi özetle.",
        "What does the glossary say about seam?",
        "Obsidian'da toplantı notlarımı ara.",
        "What did you do in the last session?",
        "Do you remember the deploy procedure?",
    ]
    .into_iter()
    .enumerate()
    {
        let (mut rt, events, _dir) = runtime_with(Prefs::default());
        let spoken = with_sources(&mut rt);
        reflexdesk::tools::client_tool(&rt, "recall_memory", json!({"query":said}))
            .await
            .unwrap();
        let voice_owner = events_named(&events, "memory_route")[0]["owner"].clone();

        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let typed = with_sources(&mut rt);
        let reply = rt
            .run(format!("t{n}"), said.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(asked(&spoken), asked(&typed), "{said}");
        let note = reply["trace"]["memory"][0].as_str().unwrap().to_owned();
        assert!(
            note.starts_with(&format!(
                "{} · read · local rule",
                voice_owner.as_str().unwrap()
            )),
            "{said}: {note}"
        );
    }
}

/// An outside MCP client reaches no memory source, by any wording.
#[tokio::test]
async fn mcp_clients_still_cannot_reach_memory() {
    let prefs = Prefs {
        screen: true,
        ..Prefs::default()
    };
    let (mut rt, _events, _dir) = runtime_with(prefs);
    let sources = with_sources(&mut rt);
    for (n, said) in [
        "Honcho'daki bilgilerimi özetle.",
        "Do you remember what language I prefer?",
        "Obsidian'da toplantı notlarımı ara.",
        "recall my locker code",
    ]
    .into_iter()
    .enumerate()
    {
        let error = rt
            .run(format!("m{n}"), said.into(), Origin::Mcp)
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "Memory is local only", "{said}");
    }
    assert!(asked(&sources).is_empty());
    let call = json!({"name":"recall_memory","arguments":{"query":"x"}});
    let access = reflexdesk::mcp::Access {
        desktop: true,
        research: true,
    };
    assert!(reflexdesk::tools::McpCall::parse(&call, access).is_err());
}

/// Ordinary requests the review sent through the run path's route. Each
/// keeps the route it has on main: the memory slot must not take them, and
/// an MCP client asking them is not refused as memory.
const NOT_MEMORY_ON_THE_RUN_PATH: &[(&str, &str)] = &[
    ("I want to find cheap flights to Berlin", "lane.model"),
    ("Search the web for Obsidian plugins", "research.web"),
    ("Do I want to take an umbrella today?", "lane.answer"),
    ("Is this project building on CI?", "lane.answer"),
    ("What's the git status of this project?", "lane.answer"),
    (
        "How many open pull requests does this project have?",
        "lane.answer",
    ),
    ("Ekranı biraz karartır mısın?", "lane.answer"),
    ("What's the weather usually like in March?", "lane.answer"),
    ("Which lesson is next in my Spanish course?", "lane.answer"),
    ("Show me the bundle size of the web app", "lane.model"),
    ("Bildiğin en iyi pizza yeri neresi?", "lane.answer"),
    ("Read this note aloud", "lane.model"),
    ("Toplantı kararlarını içeren e-postayı göster", "lane.model"),
    ("Can you always open links in Safari?", "lane.model"),
    ("Hava durumunu göstermeni istiyorum", "lane.model"),
];

#[test]
fn the_run_path_leaves_ordinary_requests_on_their_routes() {
    use reflexdesk::engine::preview::{preview, Context};
    for (said, route) in NOT_MEMORY_ON_THE_RUN_PATH {
        assert_eq!(preview(said, Context::default()).route, *route, "{said}");
    }
}

#[tokio::test]
async fn mcp_clients_are_refused_only_for_memory() {
    let prefs = Prefs {
        screen: true,
        ..Prefs::default()
    };
    let (rt, _events, _dir) = runtime_with(prefs);
    for (n, (said, _)) in NOT_MEMORY_ON_THE_RUN_PATH.iter().enumerate() {
        let refused = rt.run(format!("p{n}"), (*said).into(), Origin::Mcp).await;
        let message = refused.err().map(|e| e.to_string()).unwrap_or_default();
        assert_ne!(message, "Memory is local only", "{said}");
    }
}

/// "Recall X", "do you remember X", "what did I tell you about X" name no
/// source, so they read every source, as before the router.
#[tokio::test]
async fn recall_commands_that_name_no_source_read_every_source() {
    for (n, said) in [
        "recall the deploy procedure",
        "what do you know about the deploy procedure",
        "do you remember my sister's birthday",
        "what did I tell you about my locker",
    ]
    .into_iter()
    .enumerate()
    {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let typed = with_sources(&mut rt);
        let reply = rt
            .run(format!("r{n}"), said.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(asked(&typed), ["knowledge", "notes", "honcho"], "{said}");
        assert_eq!(reply["route"], "memory.recall", "{said}");

        let (mut rt, events, _dir) = runtime_with(Prefs::default());
        let spoken = with_sources(&mut rt);
        reflexdesk::tools::client_tool(&rt, "recall_memory", json!({"query":said}))
            .await
            .unwrap();
        assert_eq!(asked(&spoken), ["knowledge", "notes", "honcho"], "{said}");
        assert_eq!(events_named(&events, "memory_route")[0]["owner"], "all");
    }
}

#[tokio::test]
async fn a_voice_source_wins_over_a_recall_command_that_names_none() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    let sources = with_sources(&mut rt);
    let args = json!({"query":"what do you know about the deploy procedure","source":"knowledge"});
    reflexdesk::tools::client_tool(&rt, "recall_memory", args)
        .await
        .unwrap();
    assert_eq!(asked(&sources), ["knowledge"]);
}

/// "Kaydettiğim" (that I saved) and "kaydettin mi" (did you save) ask, they
/// do not save.
#[test]
fn a_turkish_past_save_is_a_question_not_a_write() {
    for said in ["Kaydettiğim iş akışlarını göster.", "Bunu kaydettin mi?"] {
        match rules(said, &Context::default()) {
            Verdict::Memory(route, _) => assert_eq!(route.op, Op::Read, "{said}"),
            _ => panic!("{said}: not routed"),
        }
    }
}

/// Saved workflows live in the workflow list, not among the facts.
#[test]
fn a_question_about_saved_workflows_lists_them() {
    use reflexdesk::engine::preview::{preview, Context};
    for said in [
        "Hangi workflow'lar kayıtlı?",
        "Which workflows do I have saved?",
        "Kaydettiğim iş akışlarını göster.",
    ] {
        assert_eq!(
            preview(said, Context::default()).route,
            "workflow.list",
            "{said}"
        );
    }
}

/// A forget said to the recall tool is not carried out yet; the read it does
/// instead still names the rule that decided, not a model.
#[tokio::test]
async fn a_rule_that_decides_a_non_read_on_the_recall_tool_is_named() {
    let (rt, events, _dir) = runtime_with(Prefs::default());
    let args = json!({"query":"Forget the fact about the old API key."});
    reflexdesk::tools::client_tool(&rt, "recall_memory", args)
        .await
        .unwrap();
    let route = &events_named(&events, "memory_route")[0];
    assert_eq!(route["by"], "rule");
    assert_eq!(route["name"], "delete");
}

// --- Writes (ticket 02) ---

/// An outside source that takes writes, can be down, and logs what it saved.
struct Pad {
    name: &'static str,
    access: Access,
    down: bool,
    slow: bool,
    saved: Mutex<Vec<String>>,
}
#[async_trait]
impl MemorySource for Pad {
    fn name(&self) -> &str {
        self.name
    }
    fn access(&self) -> Access {
        self.access
    }
    async fn recall(&self, _: &str) -> Result<Vec<Hit>> {
        Ok(vec![])
    }
    async fn save(&self, text: &str) -> Result<Value> {
        if self.slow {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        }
        anyhow::ensure!(!self.down, "connection refused");
        self.saved.lock().unwrap().push(text.to_owned());
        Ok(json!("c1"))
    }
    async fn forget(&self, _: &Value) -> Result<bool> {
        Ok(false)
    }
}
fn pad(rt: &mut Runtime, name: &'static str, access: Access, down: bool) -> Arc<Pad> {
    let pad = Arc::new(Pad {
        name,
        access,
        down,
        slow: false,
        saved: Default::default(),
    });
    rt.sources.add(pad.clone()).unwrap();
    pad
}
fn local_facts(rt: &Runtime) -> Vec<String> {
    rt.store
        .recall("", &[])
        .unwrap()
        .iter()
        .map(|hit| hit["body"].as_str().unwrap().to_owned())
        .collect()
}
async fn spoken_save(rt: &Runtime, args: Value) -> Value {
    reflexdesk::tools::client_tool(rt, "save_memory", args)
        .await
        .unwrap()
}

/// A stated preference goes to Honcho when Honcho takes writes; nothing is
/// kept on the device, and the route event names the owner.
#[tokio::test]
async fn a_spoken_preference_is_saved_to_its_owner() {
    let (mut rt, events, _dir) = runtime_with(Prefs::default());
    let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
    let reply = spoken_save(&rt, json!({"fact":"I like tables over bullet lists."})).await;
    assert_eq!(
        *honcho.saved.lock().unwrap(),
        ["I like tables over bullet lists"]
    );
    assert!(local_facts(&rt).is_empty());
    assert_eq!(reply["saved"], true);
    assert!(reply.get("route").is_none());
    let route = &events_named(&events, "memory_route")[0];
    assert_eq!(route["owner"], "honcho");
    assert_eq!(route["op"], "write");
    assert_eq!(route["by"], "rule");
    assert!(route.get("fallback").is_none());
}

/// Honcho down: the fact is kept on the device, and the reply says so in
/// the language of the words.
#[tokio::test]
async fn honcho_down_keeps_it_locally_and_says_so_tr_en() {
    for (said, kept, sentence) in [
        (
            "Bana kısa cevap ver.",
            "Bana kısa cevap ver",
            "Honcho'ya ulaşamadım, bu cihaza kaydettim",
        ),
        (
            "I like tables over bullet lists.",
            "I like tables over bullet lists",
            "Honcho was unreachable, so I kept it on this device",
        ),
    ] {
        let (mut rt, events, _dir) = runtime_with(Prefs::default());
        let honcho = pad(&mut rt, "honcho", Access::ReadWrite, true);
        let reply = spoken_save(&rt, json!({ "fact": said })).await;
        assert!(honcho.saved.lock().unwrap().is_empty());
        assert_eq!(local_facts(&rt), [kept], "{said}");
        assert_eq!(reply["saved"], true);
        let message = reply["message"].as_str().unwrap();
        assert!(message.contains(sentence), "{said}: {message}");
        assert!(message.contains("Honcho"), "{said}: {message}");
        let route = &events_named(&events, "memory_route")[0];
        assert_eq!(route["owner"], "honcho");
        assert_eq!(route["fallback"], "local");
    }
}

/// A read-only owner (Honcho and Obsidian today) or one that is off keeps
/// the write on the device, with a sentence that says which.
#[tokio::test]
async fn a_read_only_or_missing_owner_keeps_it_locally_and_says_so() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    with_sources(&mut rt);
    let reply = spoken_save(&rt, json!({"fact":"I like tables over bullet lists."})).await;
    assert_eq!(local_facts(&rt), ["I like tables over bullet lists"]);
    let message = reply["message"].as_str().unwrap();
    assert!(message.contains("could not write to Honcho"), "{message}");

    let (rt, _events, _dir) = runtime_with(Prefs::default());
    let reply = spoken_save(&rt, json!({"fact":"Bana kısa cevap ver."})).await;
    assert_eq!(local_facts(&rt), ["Bana kısa cevap ver"]);
    let message = reply["message"].as_str().unwrap();
    assert!(message.contains("Honcho kapalı"), "{message}");
}

/// The voice model's `kind` sends words with no owner cue to that source; a
/// rule that names an owner overrides it.
#[tokio::test]
async fn a_spoken_kind_is_a_hint_a_rule_overrides() {
    let (mut rt, events, _dir) = runtime_with(Prefs::default());
    let notes = pad(&mut rt, "notes", Access::Append, false);
    let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
    spoken_save(
        &rt,
        json!({"fact":"The rate limit was 60 per minute","kind":"note"}),
    )
    .await;
    assert_eq!(
        *notes.saved.lock().unwrap(),
        ["The rate limit was 60 per minute"]
    );
    assert_eq!(events_named(&events, "memory_route")[0]["by"], "model");
    spoken_save(
        &rt,
        json!({"fact":"I like tables over bullet lists.","kind":"note"}),
    )
    .await;
    assert_eq!(
        *honcho.saved.lock().unwrap(),
        ["I like tables over bullet lists"]
    );
    spoken_save(&rt, json!({"fact":"The gate code is blue","kind":"fact"})).await;
    assert_eq!(local_facts(&rt), ["The gate code is blue"]);
}

/// A typed "remember …" goes to the same owner as the spoken one, and the
/// trace names owner, op, the rule and the fallback.
#[tokio::test]
async fn a_typed_remember_goes_to_its_owner_with_a_trace() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    pad(&mut rt, "honcho", Access::ReadWrite, true);
    let reply = rt
        .run(
            "w1".into(),
            "Remember that I like tables over bullet lists.".into(),
            Origin::Local,
        )
        .await
        .unwrap();
    assert_eq!(reply["route"], "memory.save");
    assert_eq!(reply["saved"], true);
    assert!(reply["message"]
        .as_str()
        .unwrap()
        .contains("Honcho was unreachable, so I kept it on this device"));
    // The run path keeps the words after "remember that" as they were typed.
    assert_eq!(local_facts(&rt), ["I like tables over bullet lists."]);
    assert_eq!(
        reply["trace"]["memory"],
        json!(["honcho · write · local rule preference · local store fallback"])
    );
}

/// "Remember this for later." with no previous result asks and saves
/// nothing, typed or spoken.
#[tokio::test]
async fn remember_this_with_no_previous_result_asks() {
    let (rt, _events, _dir) = runtime_with(Prefs::default());
    let reply = rt
        .run(
            "m1".into(),
            "Remember this for later.".into(),
            Origin::Local,
        )
        .await
        .unwrap();
    assert_ne!(reply["saved"], true);
    assert!(reply["message"]
        .as_str()
        .unwrap()
        .contains("What should I save"));
    assert!(local_facts(&rt).is_empty());

    // The last reply in the chat is saved instead: see the actor's own
    // test in `memory/act.rs`. A typed chat gets a reply only from a model.

    // The voice model has no last result to give: it is asked for the words.
    let (rt, _events, _dir) = runtime_with(Prefs::default());
    let reply = spoken_save(&rt, json!({"fact":"this"})).await;
    assert_ne!(reply["saved"], true);
    assert!(local_facts(&rt).is_empty());
}

/// Saving how a task was done stays a workflow save: the memory slot does
/// not take these words (rows 44, 45, 50).
#[test]
fn workflow_saves_keep_their_path() {
    use reflexdesk::engine::preview::{preview, Context};
    for said in [
        "Save this sequence as a workflow called \"deploy check\".",
        "Bu öğretilen akışı kaydet.",
        "Bu görevi nasıl yaptığını hatırla, bir dahaki sefere de aynı yap.",
        "Remember how you did that.",
        "save this workflow as Weekly report",
    ] {
        let route = preview(said, Context::default()).route;
        assert!(!route.starts_with("memory."), "{said}: {route}");
    }
}

/// A slow owner, a read-only one and a down default write source: each
/// leaves the words in the local store itself, with a sentence for each.
#[tokio::test]
async fn every_failing_owner_falls_back_to_the_local_store_itself() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    let slow = Arc::new(Pad {
        name: "honcho",
        access: Access::ReadWrite,
        down: false,
        slow: true,
        saved: Default::default(),
    });
    rt.sources.add(slow).unwrap();
    pad(&mut rt, "notes", Access::ReadOnly, false);
    // A configured write source is not the local store: a fallback skips it.
    rt.sources.write_to("honcho").unwrap();
    let started = std::time::Instant::now();
    let reply = spoken_save(&rt, json!({"fact":"I like tables over bullet lists."})).await;
    assert!(started.elapsed() < std::time::Duration::from_secs(4));
    let message = reply["message"].as_str().unwrap();
    assert!(message.contains("Honcho was unreachable"), "{message}");
    let reply = spoken_save(
        &rt,
        json!({"fact":"The rate limit was 60 per minute","kind":"note"}),
    )
    .await;
    let message = reply["message"].as_str().unwrap();
    assert!(message.contains("could not write to Obsidian"), "{message}");
    assert_eq!(
        local_facts(&rt),
        [
            "The rate limit was 60 per minute",
            "I like tables over bullet lists"
        ]
    );
}

/// History shows the save's sentence, so a typing user learns that Honcho
/// was not reached; a reply with no sentence still says "Memory saved".
#[tokio::test]
async fn a_typed_save_shows_its_sentence_in_history() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    pad(&mut rt, "honcho", Access::ReadWrite, true);
    rt.run(
        "h1".into(),
        "Remember that I like tables over bullet lists.".into(),
        Origin::Local,
    )
    .await
    .unwrap();
    let turns = rt.store.conversation().unwrap();
    let text = turns.last().unwrap()["text"].as_str().unwrap().to_owned();
    assert_eq!(text, "Honcho was unreachable, so I kept it on this device.");
}

/// A save routed to the local store lands there, even when a write source
/// is configured: "Saved." must be true of this device.
#[tokio::test]
async fn a_local_save_ignores_a_configured_write_source() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    let team = pad(&mut rt, "team", Access::ReadWrite, false);
    rt.sources.write_to("team").unwrap();
    let reply = spoken_save(&rt, json!({"fact":"The gate code is blue","kind":"fact"})).await;
    assert_eq!(reply["message"], "Saved.");
    assert!(team.saved.lock().unwrap().is_empty());
    assert_eq!(local_facts(&rt), ["The gate code is blue"]);
}
