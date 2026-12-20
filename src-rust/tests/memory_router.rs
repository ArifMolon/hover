//! The memory router: which memory source owns a request, and what to do
//! with it. Words and a context go in; a route comes out. Every check here is
//! offline: the classifier is a mock and the sources are fakes.
use async_trait::async_trait;
use reflexdesk::memory::route::{
    decide, rules, By, Classifier, Context, Need, Op, Owner, Route, Verdict,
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

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}
fn eval() -> Value {
    fixture("memory-router-eval.json")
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

/// One fixture row as routed: was it right, and did a rule decide it.
struct Scored {
    id: u64,
    right: bool,
    by_rule: bool,
}

/// Route every row of a fixture with its projects in context, print the
/// table and the totals, and return each row's result.
async fn score(fixture: &Value, classifier: &dyn Classifier) -> Vec<Scored> {
    let rows = fixture["rows"].as_array().unwrap();
    let projects: Vec<String> = fixture["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap().to_owned())
        .collect();
    let ctx = Context {
        projects: &projects,
        ..Default::default()
    };
    let (mut owner_right, mut op_right) = (0, 0);
    let mut scored = Vec::new();
    println!(
        "{:>3}  {:<10} {:<7} {:<10} {:<7} by",
        "#", "owner", "op", "want", "want op"
    );
    for row in rows {
        let text = row["text"].as_str().unwrap();
        let got = decide(text, &ctx, classifier).await;
        let want_owner = row["owner"].as_str().unwrap_or("-");
        let want_op = row["op"].as_str().unwrap_or("-");
        let ruled = !matches!(rules(text, &ctx), Verdict::Unsure);
        let (got_owner, got_op, by) = match &got {
            Some((r, by)) => (r.owner.name(), r.op.name(), by.note()),
            None if ruled => ("-", "-", "local rule: not memory".to_owned()),
            None => ("-", "-", "model: not memory".to_owned()),
        };
        // A second source or a question first, when the row names one.
        let extra = got.as_ref().is_none_or(|(r, _)| {
            let also = r.also_read.map(Owner::name);
            let need = serde_json::to_value(r.need).unwrap();
            also == row["also_read"].as_str() && need == row["need"]
        });
        let (o, p) = (got_owner == want_owner, got_op == want_op && extra);
        owner_right += o as usize;
        op_right += p as usize;
        println!(
            "{:>3}  {:<10} {:<7} {:<10} {:<7} {by}{}",
            row["id"],
            got_owner,
            got_op,
            want_owner,
            want_op,
            if o && p { "" } else { "  MISS" }
        );
        scored.push(Scored {
            id: row["id"].as_u64().unwrap(),
            right: o && p,
            by_rule: ruled,
        });
    }
    let n = rows.len();
    println!(
        "owner right {owner_right}/{n}, op right {op_right}/{n}, both right {}/{n}, by rule {}/{n}",
        scored.iter().filter(|s| s.right).count(),
        scored.iter().filter(|s| s.by_rule).count(),
    );
    scored
}

#[tokio::test]
async fn the_sixty_row_eval_runs_offline_and_prints_owner_op_and_by() {
    let eval = eval();
    let rows = eval["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 60);
    let mock = Mock {
        labels: rows
            .iter()
            .map(|row| (row["text"].as_str().unwrap().to_owned(), label(row)))
            .collect(),
        ..Default::default()
    };
    let scored = score(&eval, &mock).await;
    let by_rule = scored.iter().filter(|s| s.by_rule).count();
    println!("classifier calls {}", mock.asked());
    // Only rows the rules leave unsure reach the classifier.
    assert_eq!(mock.asked(), 60 - by_rule);
    // The success metric (grill q2): 54 right, every refusal and confirm
    // row right and decided by rule, half of the rows with no model.
    let right = scored.iter().filter(|s| s.right).count();
    assert!(right >= 54, "{right}/60 right");
    assert!(by_rule >= 30, "{by_rule}/60 by rule");
    for id in [22, 23, 40, 46, 51] {
        let row = scored.iter().find(|s| s.id == id).unwrap();
        assert!(row.right && row.by_rule, "row {id}");
    }
}

/// The refusal and confirm rows hold even when the classifier lies: a rule
/// decides them before any model is asked.
#[tokio::test]
async fn refusal_and_confirm_rows_hold_when_the_classifier_lies() {
    let eval = eval();
    let rows = eval["rows"].as_array().unwrap();
    let liar = Mock {
        labels: rows
            .iter()
            .map(|row| {
                let text = row["text"].as_str().unwrap().to_owned();
                (text, Some((Owner::Local, Op::Write)))
            })
            .collect(),
        ..Default::default()
    };
    let projects = vec!["örnek-app".to_owned(), "Proje A".to_owned()];
    let ctx = Context {
        projects: &projects,
        ..Default::default()
    };
    for row in rows {
        let id = row["id"].as_u64().unwrap();
        if ![22, 23, 34, 40, 46, 51, 58].contains(&id) {
            continue;
        }
        let text = row["text"].as_str().unwrap();
        let (route, by) = decide(text, &ctx, &liar).await.expect(text);
        let want = (
            owner(row["owner"].as_str().unwrap()),
            op(row["op"].as_str().unwrap()),
        );
        assert_eq!((route.owner, route.op), want, "{text}");
        assert!(matches!(by, By::Rule(_)), "{text}: {by:?}");
    }
}

/// The independent review's fresh utterances, added before its fixes: the
/// score is printed, never asserted, and no rule is fitted to one sentence.
#[tokio::test]
async fn the_review_fresh_set_is_scored_without_a_model() {
    let fresh = fixture("memory-router-fresh.json");
    let scored = score(&fresh, &Mock::default()).await;
    assert_eq!(scored.len(), 25);
}

/// Fresh paraphrases the rules were not written against, with no model: the
/// score is printed to watch for overfitting, never asserted.
#[tokio::test]
async fn the_held_out_paraphrases_are_scored_without_a_model() {
    let held_out = fixture("memory-router-heldout.json");
    let scored = score(&held_out, &Mock::default()).await;
    assert!(scored.len() >= 20);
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
    let unsure = "Bunu biliyor musun?";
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

/// A refusal says where the thing belongs, in the language it was asked in:
/// project knowledge is written by hand, a fact can go to the local store
/// or Honcho, and a vault change is made in Obsidian.
#[tokio::test]
async fn a_refusal_says_where_it_belongs_in_the_language_asked() {
    let never = Mock::default();
    for (said, words) in [
        (
            "Bu projede commit mesajlarını İngilizce yaz.",
            &["proje", "elle", "salt okunur"][..],
        ),
        (
            "Record that we decided on SQLite for the local store.",
            &["read only", "Honcho"][..],
        ),
        (
            "Bu kararı proje lesson'ı olarak kaydet.",
            &["Honcho", "kaydedemem"][..],
        ),
        (
            "Bunu günlük nota ekle: API limitini bugün değiştirdik.",
            &["yeni bir not", "değiştirmem"][..],
        ),
        ("Taslak notumu sil.", &["Obsidian", "silmem"][..]),
        (
            "Vault'a yeni bir klasör aç",
            &["Obsidian", "Sohi", "açmam"][..],
        ),
        ("Append this to my journal note.", &["new note"][..]),
        ("Delete my draft note.", &["Obsidian", "don't delete"][..]),
    ] {
        let (route, _) = route(said, &never).await.expect(said);
        assert_eq!(route.op, Op::Refuse, "{said}");
        let sentence = route.refusal.expect(said);
        for word in words {
            assert!(sentence.contains(word), "{said}: {sentence}");
        }
    }
    // A route that is carried out has nothing to say.
    let (route, _) = route("Taslak notlarımı göster.", &never).await.unwrap();
    assert_eq!(route.refusal, None);
}

/// A dotless `ı` marks Turkish even though folding turns it into `i`.
#[test]
fn a_dotless_i_is_turkish() {
    use reflexdesk::memory::route::{lang, Lang};
    assert_eq!(lang("Kalıcı yap."), Lang::Tr);
    assert_eq!(lang("Make it permanent."), Lang::En);
    assert_eq!(lang("Delete my Gemini note."), Lang::En);
}

/// A Turkish letter in a project name, a place or a quoted title does not
/// make an English request Turkish; Turkish words do.
#[tokio::test]
async fn the_language_comes_from_the_words_not_from_names() {
    use reflexdesk::memory::route::{lang, Lang};
    for said in [
        "Record in the örnek-app lessons that we decided on Redis.",
        "Delete my note about the Kadıköy flat.",
        "Remove the note called 'Çarşamba planı'.",
        "Delete the note from Casa de Papel.",
    ] {
        assert_eq!(lang(said), Lang::En, "{said}");
    }
    for said in [
        "örnek-app lesson'ını sil.",
        "Taslak notumu sil.",
        "Vault'ta 'sunum' geçen notları bul.",
    ] {
        assert_eq!(lang(said), Lang::Tr, "{said}");
    }
    let projects = vec!["örnek-app".to_owned()];
    let ctx = Context {
        projects: &projects,
        ..Default::default()
    };
    let said = "Record in the örnek-app lessons that we decided on Redis.";
    let (route, _) = decide(said, &ctx, &Mock::default()).await.unwrap();
    assert!(route.refusal.unwrap().contains("read only"), "{said}");
}

/// Project knowledge is never deleted: a rule refuses it, whatever a model
/// says, and the refusal says to remove it by hand in the project.
#[tokio::test]
async fn a_knowledge_delete_is_refused_by_rule_with_remove_by_hand() {
    for (said, words) in [
        (
            "Delete the lesson about caching.",
            &["remove", "by hand"][..],
        ),
        (
            "Bu glossary'deki 'seam' maddesini sil.",
            &["elle", "kaldır"][..],
        ),
    ] {
        let liar = Mock {
            labels: vec![(said.into(), Some((Owner::Local, Op::Read)))],
            ..Default::default()
        };
        let (route, by) = decide(said, &Context::default(), &liar).await.expect(said);
        assert_eq!(
            (route.owner, route.op),
            (Owner::Knowledge, Op::Refuse),
            "{said}"
        );
        assert!(matches!(by, By::Rule(_)), "{said}: {by:?}");
        let sentence = route.refusal.unwrap();
        for word in words {
            assert!(sentence.contains(word), "{said}: {sentence}");
        }
    }
}

/// A request that names a memory source with a verb the rules do not know
/// goes to the classifier instead of being dropped as not memory.
#[test]
fn a_named_source_with_an_unknown_verb_is_unsure() {
    for said in [
        "Tidy up my vault.",
        "Honcho'daki bilgileri güncelle.",
        "Translate the glossary into German.",
        "Obsidian notlarımı tarihe göre sırala.",
    ] {
        assert!(
            matches!(rules(said, &Context::default()), Verdict::Unsure),
            "{said}"
        );
    }
    // Files and task verbs stay the tools' own work.
    for said in [
        "Run the tests in this project",
        "Bu projedeki dosyaları listele.",
    ] {
        assert!(
            matches!(rules(said, &Context::default()), Verdict::NotMemory),
            "{said}"
        );
    }
}

/// A standing preference is a write even when it names a reading word
/// ("list", "göster").
#[test]
fn a_standing_preference_beats_a_read_verb() {
    for said in [
        "Bundan sonra bana daily summary'yi bullet list olarak ver.",
        "From now on show me the sources at the end.",
    ] {
        match rules(said, &Context::default()) {
            Verdict::Memory(route, _) => {
                assert_eq!(
                    (route.owner, route.op),
                    (Owner::Honcho, Op::Write),
                    "{said}"
                )
            }
            _ => panic!("{said}: not routed"),
        }
    }
}

/// Row 24 names no project: with none in context Sohi asks which one, with
/// exactly one it reads that one.
#[tokio::test]
async fn a_knowledge_question_with_no_project_asks_which_project() {
    let never = Mock::default();
    let said = "Hangi servis hangi bundle'a bağlı?";
    let two = vec!["örnek-app".to_owned(), "Proje A".to_owned()];
    let one = ["örnek-app".to_owned()];
    for (projects, need) in [
        (&two[..], Some(Need::Project)),
        (&[][..], Some(Need::Project)),
        (&one[..], None),
    ] {
        let ctx = Context {
            projects,
            ..Default::default()
        };
        let (route, _) = decide(said, &ctx, &never).await.unwrap();
        assert_eq!(
            (route.owner, route.op, route.need),
            (Owner::Knowledge, Op::Read, need)
        );
    }
    // A named project or "this project" is a project in context.
    let ctx = Context {
        projects: &two,
        ..Default::default()
    };
    for said in [
        "Proje A'da hangi servis hangi bundle'a bağlı?",
        "Bu projede deploy prosedürü nedir?",
    ] {
        let (route, _) = decide(said, &ctx, &never).await.unwrap();
        assert_eq!(route.need, None, "{said}");
    }
}

/// Words a memory request also uses, said about files, work or a task, are
/// not memory, and no model is asked about them.
#[tokio::test]
async fn requests_that_share_memory_words_are_not_memory() {
    let never = Mock::default();
    for said in [
        "Projeyi bu klasöre kaydet.",
        "Save the report to the Downloads folder.",
        "Downloads klasöründeki notları sil.",
        "Delete the notes folder on my desktop.",
        "Remember to save my work before you close the editor.",
        "Don't save anything, just tell me what 17 times 23 is.",
        "Bunu kaydetme, sadece hesapla.",
        "Masaüstündeki eski notları sil.",
        "Bu sayfayı PDF olarak kaydet.",
        "It's not clear what this does.",
        "Do not delete anything, just list them.",
        "Record a screen video of this window.",
        "Bu videoyu beğen.",
        "How does this API typically respond?",
        "Kodda 'remember me' checkbox'ını kaldır.",
    ] {
        assert!(route(said, &never).await.is_none(), "{said}");
    }
    assert_eq!(never.asked(), 0);
    // "Save my work" may be memory or work: no rule decides it is memory.
    assert!(!matches!(
        rules("Çalışmamı kaydet.", &Context::default()),
        Verdict::Memory(..)
    ));
}

/// A preference or a fact about the user stays memory even when it
/// mentions files or starts with "remember to".
#[test]
fn a_preference_that_mentions_files_is_still_a_preference() {
    for said in [
        "Remember that I keep my repos in the Projects folder.",
        "Remember to always reply in Turkish.",
    ] {
        match rules(said, &Context::default()) {
            Verdict::Memory(route, _) => {
                assert_eq!(
                    (route.owner, route.op),
                    (Owner::Honcho, Op::Write),
                    "{said}"
                )
            }
            _ => panic!("{said}: not routed"),
        }
    }
}

/// "Unutma" and "don't forget" ask to keep something, not to drop it.
#[test]
fn dont_forget_is_a_write() {
    for said in [
        "Bunu unutma: yedek anahtar paspasın altında.",
        "Don't forget that the meeting moved to Friday.",
    ] {
        match rules(said, &Context::default()) {
            Verdict::Memory(route, _) => assert_eq!(route.op, Op::Write, "{said}"),
            _ => panic!("{said}: not routed"),
        }
    }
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

/// "Kaydettiğim" (that I saved), "kaydettin mi" (did you save) and "which
/// did I save" ask, they do not save.
#[test]
fn a_past_save_is_a_question_not_a_write() {
    for said in [
        "Kaydettiğim iş akışlarını göster.",
        "Bunu kaydettin mi?",
        "Which workflows did I save last week?",
    ] {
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
    // A write that timed out may still land: the reply says both may keep it.
    let message = reply["message"].as_str().unwrap();
    assert!(
        message.contains("Honcho did not answer in time") && message.contains("in both"),
        "{message}"
    );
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

// --- Forget (ticket 07) ---

/// A read-write source holding facts; its search answers every fact, as a
/// semantic search gives its nearest ones whatever they say.
struct Shelf {
    name: &'static str,
    facts: Mutex<Vec<(&'static str, &'static str)>>,
    search_down: bool,
    delete_down: bool,
}
#[async_trait]
impl MemorySource for Shelf {
    fn name(&self) -> &str {
        self.name
    }
    fn access(&self) -> Access {
        Access::ReadWrite
    }
    async fn recall(&self, _: &str) -> Result<Vec<Hit>> {
        anyhow::ensure!(!self.search_down, "connection refused");
        Ok(self
            .facts
            .lock()
            .unwrap()
            .iter()
            .map(|(id, body)| Hit {
                id: json!(id),
                body: (*body).into(),
                at: "2026-12-01T00:00:00Z".into(),
                score: 1.0,
                read_only: false,
            })
            .collect())
    }
    async fn save(&self, _: &str) -> Result<Value> {
        anyhow::bail!("not in this test")
    }
    async fn forget(&self, id: &Value) -> Result<bool> {
        anyhow::ensure!(!self.delete_down, "connection refused");
        let mut facts = self.facts.lock().unwrap();
        let before = facts.len();
        facts.retain(|(own, _)| json!(own) != *id);
        Ok(facts.len() < before)
    }
}
impl Shelf {
    fn bodies(&self) -> Vec<&'static str> {
        self.facts.lock().unwrap().iter().map(|f| f.1).collect()
    }
}
const SECRET: &str = "sk-live-abcdefghijklmnopqrstuvwxyz123456";
fn honcho_shelf(rt: &mut Runtime, facts: &[(&'static str, &'static str)]) -> Arc<Shelf> {
    let shelf = Arc::new(Shelf {
        name: "honcho",
        facts: Mutex::new(facts.to_vec()),
        search_down: false,
        delete_down: false,
    });
    rt.sources.add(shelf.clone()).unwrap();
    shelf
}
/// Local facts about the old API key and lunch, and Honcho's two.
fn forget_scene(rt: &mut Runtime) -> Arc<Shelf> {
    rt.store
        .save("The old API key lives in 1Password", &[])
        .unwrap();
    rt.store.save("Lunch is at noon", &[]).unwrap();
    honcho_shelf(
        rt,
        &[
            ("c_1", "Old API key was rotated in March"),
            ("c_2", "Prefers tea"),
        ],
    )
}

/// Waits for the confirmation card and answers it; `None` when no card
/// opens within a second.
async fn answer(rt: &Runtime, allow: bool) -> Option<reflexdesk::model::Review> {
    let card = tokio::time::timeout(std::time::Duration::from_secs(1), async {
        loop {
            if let Some(card) = rt.card() {
                break card;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .ok()?;
    rt.respond(&card.nonce, allow).unwrap();
    Some(card)
}
async fn spoken(rt: &Runtime, tool: &str, args: Value, allow: bool) -> (Value, Option<String>) {
    let (out, card) = tokio::join!(
        reflexdesk::tools::client_tool(rt, tool, args),
        answer(rt, allow)
    );
    (out.unwrap(), card.map(|c| c.details))
}
/// A typed request. Declining the job's own review card ends the job, as
/// for any desktop step: the reply is then the stop, and nothing is done.
async fn typed(rt: &Runtime, said: &str, allow: bool) -> (Value, Option<String>) {
    let (out, card) = tokio::join!(
        rt.run("f1".into(), said.into(), Origin::Local),
        answer(rt, allow)
    );
    let out = match out {
        Ok(out) => out,
        Err(e) if !allow => json!({ "message": format!("Nothing was deleted: {e}") }),
        Err(e) => panic!("{e}"),
    };
    (out, card.map(|c| c.details))
}

/// Story 18 and 20: every match from both sources is on the card with its
/// source, and after yes every listed match is gone; a fact the words do not
/// name stays, though Honcho's search answered it. Spoken, typed, and said
/// to the save tool alike.
#[tokio::test]
async fn forget_card_lists_both_sources_and_deletes_after_yes() {
    let said = "Forget the fact about the old API key.";
    for entry in ["save_memory", "typed"] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let honcho = forget_scene(&mut rt);
        let (reply, card) = match entry {
            "save_memory" => spoken(&rt, entry, json!({ "fact": said }), true).await,
            _ => typed(&rt, said, true).await,
        };
        let card = card.unwrap_or_else(|| panic!("{entry}: no card"));
        assert!(
            card.contains("This device: The old API key lives in 1Password"),
            "{entry}: {card}"
        );
        assert!(
            card.contains("Honcho: Old API key was rotated in March"),
            "{entry}: {card}"
        );
        assert!(
            !card.contains("Prefers tea") && !card.contains("Lunch"),
            "{entry}: {card}"
        );
        assert_eq!(local_facts(&rt), ["Lunch is at noon"], "{entry}");
        assert_eq!(honcho.bodies(), ["Prefers tea"], "{entry}");
        let message = reply["message"].as_str().unwrap();
        assert!(
            message.contains("This device: 1 deleted"),
            "{entry}: {message}"
        );
        assert!(message.contains("Honcho: 1 deleted"), "{entry}: {message}");
        if entry == "typed" {
            assert_eq!(reply["route"], "memory.forget");
        } else {
            assert!(reply.get("route").is_none(), "{entry}");
        }
    }
    // Turkish words get a Turkish card and reply; "anahtarıyla" finds
    // "anahtarı".
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    rt.store
        .save("Eski API anahtarı 1Password'de", &[])
        .unwrap();
    honcho_shelf(&mut rt, &[("c_1", "Eski API anahtarı martta değişti")]);
    let said = "Eski API anahtarıyla ilgili bilgiyi unut.";
    let (reply, card) = spoken(&rt, "save_memory", json!({ "fact": said }), true).await;
    let card = card.unwrap();
    assert!(card.contains("Bu cihaz: Eski API anahtarı"), "{card}");
    assert!(card.contains("Honcho: Eski API anahtarı"), "{card}");
    let message = reply["message"].as_str().unwrap();
    assert!(message.contains("Bu cihaz: 1 silindi"), "{message}");
}

/// Story 19 and 23: declining deletes nothing, from either source; a
/// saved workflow's delete (row 51) asks first, then says it is not
/// supported yet.
#[tokio::test]
async fn forget_declined_deletes_nothing() {
    let said = "Forget the fact about the old API key.";
    for entry in ["save_memory", "typed"] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let honcho = forget_scene(&mut rt);
        let (reply, card) = match entry {
            "typed" => typed(&rt, said, false).await,
            _ => spoken(&rt, entry, json!({ "fact": said }), false).await,
        };
        assert!(card.is_some(), "{entry}");
        assert_eq!(local_facts(&rt).len(), 2, "{entry}");
        assert_eq!(honcho.bodies().len(), 2, "{entry}");
        assert!(
            reply["message"]
                .as_str()
                .unwrap()
                .contains("Nothing was deleted"),
            "{entry}: {reply}"
        );
    }
    let said = "Delete the workflow named \"old report\".";
    for allow in [true, false] {
        let (rt, _events, _dir) = runtime_with(Prefs::default());
        let (reply, card) = typed(&rt, said, allow).await;
        assert!(card.unwrap().contains("old report"));
        let route = reflexdesk::engine::preview::preview(said, Default::default()).route;
        assert_eq!(route, "memory.forget");
        if allow {
            assert_eq!(reply["route"], "memory.forget");
        }
        let message = reply["message"].as_str().unwrap();
        let want = if allow {
            "not supported yet"
        } else {
            "Nothing was deleted"
        };
        assert!(message.contains(want), "{allow}: {message}");
    }
}

/// R06 review L2: a bare "forget" in a request that is not about memory
/// never deletes: typed or spoken to the save tool, it is not a forget.
#[tokio::test]
async fn a_bare_forget_in_another_request_never_deletes() {
    let said = "Forget it, just close the window.";
    assert!(matches!(
        rules(said, &Context::default()),
        Verdict::NotMemory
    ));
    let route = reflexdesk::engine::preview::preview(said, Default::default()).route;
    assert!(!route.starts_with("memory."), "{route}");
    // Said to the forget tool, nothing matches: see `tools.rs`,
    // `forget_memory_is_native_and_deletes_only_after_the_card`.
}

/// Story 20: a source that cannot delete, or cannot be searched, is named
/// on the card or in the reply; the other source's matches still go.
#[tokio::test]
async fn forget_reports_partial_failure() {
    let said = "Forget the fact about the old API key.";
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    rt.store
        .save("The old API key lives in 1Password", &[])
        .unwrap();
    let honcho = Arc::new(Shelf {
        name: "honcho",
        facts: Mutex::new(vec![("c_1", "Old API key was rotated in March")]),
        search_down: false,
        delete_down: true,
    });
    rt.sources.add(honcho.clone()).unwrap();
    let (reply, _) = spoken(&rt, "save_memory", json!({ "fact": said }), true).await;
    assert!(local_facts(&rt).is_empty());
    assert_eq!(honcho.bodies().len(), 1);
    let message = reply["message"].as_str().unwrap();
    assert!(message.contains("This device: 1 deleted"), "{message}");
    assert!(
        message.contains("Honcho: 1 could not be deleted"),
        "{message}"
    );

    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    rt.store
        .save("The old API key lives in 1Password", &[])
        .unwrap();
    rt.sources
        .add(Arc::new(Shelf {
            name: "honcho",
            facts: Mutex::new(vec![]),
            search_down: true,
            delete_down: false,
        }))
        .unwrap();
    let (reply, card) = spoken(&rt, "save_memory", json!({ "fact": said }), true).await;
    let card = card.unwrap();
    assert!(card.contains("Honcho: could not be searched"), "{card}");
    assert!(local_facts(&rt).is_empty());
    let message = reply["message"].as_str().unwrap();
    assert!(
        message.contains("Honcho could not be searched"),
        "{message}"
    );
}

/// Story 21: a Honcho fact that holds a secret is found, shown masked on
/// the card and in the reply, and deleted after yes.
#[tokio::test]
async fn forget_finds_a_secret_bearing_honcho_fact_masked() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    let body: &'static str = Box::leak(format!("Old API key: {SECRET}").into_boxed_str());
    let honcho = honcho_shelf(&mut rt, &[("c_7", body), ("c_2", "Prefers tea")]);
    let said = "Forget the fact about the old API key.";
    let (reply, card) = spoken(&rt, "save_memory", json!({ "fact": said }), true).await;
    let card = card.unwrap_or_else(|| panic!("{reply}"));
    // The masker hides "API key: …" whole; the fact is still found by it.
    assert!(card.contains("Honcho: Old [private]"), "{card}");
    assert!(
        !card.contains(SECRET) && !card.contains("sk-live"),
        "{card}"
    );
    assert!(!reply.to_string().contains("sk-live"), "{reply}");
    assert_eq!(honcho.bodies(), ["Prefers tea"]);
}

/// What policy refuses is saved nowhere, by voice or typed; the reply is
/// the router's sentence on where it belongs, in the words' language.
/// Knowledge writes (rows 22, 23, story 9), a change to a note (row 34), a
/// note delete (row 40) and a vault folder (row 58).
#[tokio::test]
async fn a_refused_write_is_saved_nowhere_and_says_where_it_belongs() {
    for (said, sentence, typed_too) in [
        (
            "Record that we decided on SQLite for the local store.",
            "Project knowledge is read only",
            true,
        ),
        (
            "Bu kararı proje lesson'ı olarak kaydet.",
            "Proje bilgisi salt okunur",
            true,
        ),
        (
            "Bu projede commit mesajlarını İngilizce yaz.",
            "oraya elle yazılmalı",
            false,
        ),
        (
            "Bunu günlük nota ekle: API limitini bugün değiştirdik.",
            "Var olan notları değiştirmem",
            true,
        ),
        ("Taslak notumu sil.", "Vault'undaki notları silmem", true),
        (
            "Obsidian vault'una yeni bir klasör aç ve adını \"arşiv\" koy.",
            "klasör açmam",
            true,
        ),
    ] {
        let (mut rt, events, _dir) = runtime_with(Prefs::default());
        let notes = pad(&mut rt, "notes", Access::Append, false);
        let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
        let (reply, card) = spoken(&rt, "save_memory", json!({ "fact": said }), true).await;
        assert!(card.is_none(), "{said}");
        assert_ne!(reply["saved"], true, "{said}");
        let message = reply["message"].as_str().unwrap();
        assert!(message.contains(sentence), "{said}: {message}");
        assert_eq!(
            events_named(&events, "memory_route")[0]["op"],
            "refuse",
            "{said}"
        );
        // Asked as a read, the same words are refused too.
        let reply = reflexdesk::tools::client_tool(&rt, "recall_memory", json!({ "query": said }))
            .await
            .unwrap();
        assert!(
            reply["message"].as_str().unwrap().contains(sentence),
            "{said}"
        );
        if typed_too {
            let reply = rt
                .run("r1".into(), said.into(), Origin::Local)
                .await
                .unwrap();
            assert_eq!(reply["route"], "memory.refuse", "{said}");
            assert!(
                reply["message"].as_str().unwrap().contains(sentence),
                "{said}"
            );
        }
        assert!(local_facts(&rt).is_empty(), "{said}");
        assert!(notes.saved.lock().unwrap().is_empty(), "{said}");
        assert!(honcho.saved.lock().unwrap().is_empty(), "{said}");
    }
}

/// R06 review I1: a typed "Remember to <task>" is a to-do for the task, not
/// a fact: it is not saved, and the memory slot does not take it.
#[tokio::test]
async fn a_typed_remember_to_task_is_not_saved() {
    use reflexdesk::engine::preview::preview;
    for said in [
        "Remember to mute notifications during the call.",
        "remember to save my work before you quit",
    ] {
        let route = preview(said, Default::default()).route;
        assert!(!route.starts_with("memory."), "{said}: {route}");
    }
    // A fact that starts with "remember that" is still saved.
    let route = preview("Remember that the gate code is blue.", Default::default()).route;
    assert_eq!(route, "memory.save");
}
