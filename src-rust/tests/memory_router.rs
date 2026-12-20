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
    let projects: Vec<String> = fixture["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap().to_owned())
        .collect();
    score_in(fixture, classifier, &projects).await
}

/// `score` with these projects in context instead of the fixture's.
async fn score_in(
    fixture: &Value,
    classifier: &dyn Classifier,
    projects: &[String],
) -> Vec<Scored> {
    let rows = fixture["rows"].as_array().unwrap();
    let ctx = Context {
        projects,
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

/// C-M1: the eval again, with the context production builds. The projects
/// come from project knowledge over two bound bundles, as each entry point
/// fills them; and once with no context at all. Both scores are printed;
/// the production one must reach the metric with the safety rows right.
#[tokio::test]
async fn the_eval_holds_with_the_context_production_builds() {
    use reflexdesk::memory::{bound::Config, okf::Knowledge};
    let eval = eval();
    let rows = eval["rows"].as_array().unwrap();
    let mock = Mock {
        labels: rows
            .iter()
            .map(|row| (row["text"].as_str().unwrap().to_owned(), label(row)))
            .collect(),
        ..Default::default()
    };
    let root = tempfile::tempdir().unwrap();
    for project in ["örnek-app", "Proje A"] {
        let bundle = root.path().join(project).join("docs/knowledge");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(bundle.join("index.md"), "---\ntitle: Index\n---\n").unwrap();
        std::fs::write(
            bundle.join("deploy.md"),
            "---\ntitle: Deploy\n---\n\nDeploys on Friday.\n",
        )
        .unwrap();
    }
    let knowledge = Knowledge::new(Config {
        folders: vec![root.path().to_owned()],
        ..Config::default()
    });
    knowledge.refresh();
    let mut production = knowledge.projects();
    production.sort();
    assert_eq!(production, ["Proje A", "örnek-app"]);

    println!("production context: {production:?}");
    let scored = score_in(&eval, &mock, &production).await;
    let right = scored.iter().filter(|s| s.right).count();
    println!("production context: {right}/60 right");
    assert!(right >= 54, "production context: {right}/60 right");
    for id in [22, 23, 40, 46, 51] {
        let row = scored.iter().find(|s| s.id == id).unwrap();
        assert!(row.right && row.by_rule, "production context: row {id}");
    }

    // F-H2: the names Arif's bound folders really have, the assistant's
    // own name and ordinary words among them.
    let root = tempfile::tempdir().unwrap();
    for project in REAL_PROJECTS {
        let bundle = root.path().join(project).join("docs/knowledge");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(bundle.join("index.md"), "---\ntitle: Index\n---\n").unwrap();
    }
    let knowledge = Knowledge::new(Config {
        folders: vec![root.path().to_owned()],
        ..Config::default()
    });
    knowledge.refresh();
    let mut real = knowledge.projects();
    real.sort();
    println!("real names: {real:?}");
    let scored = score_in(&eval, &mock, &real).await;
    let right = scored.iter().filter(|s| s.right).count();
    println!("real names: {right}/60 right");
    assert!(right >= 54, "real names: {right}/60 right");
    for id in [22, 23, 40, 46, 51] {
        let row = scored.iter().find(|s| s.id == id).unwrap();
        assert!(row.right && row.by_rule, "real names: row {id}");
    }

    println!("no context:");
    let scored = score_in(&eval, &mock, &[]).await;
    let right = scored.iter().filter(|s| s.right).count();
    println!("no context: {right}/60 right");
    for id in [22, 23, 40, 46, 51] {
        let row = scored.iter().find(|s| s.id == id).unwrap();
        assert!(row.right && row.by_rule, "no context: row {id}");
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
    // G-L2: every row right with Arif's real project names too.
    let real: Vec<String> = REAL_PROJECTS.iter().map(|p| p.to_string()).collect();
    let scored = score_in(&held_out, &Mock::default(), &real).await;
    let right = scored.iter().filter(|s| s.right).count();
    assert_eq!(right, scored.len(), "real names: {right}/{}", scored.len());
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

// --- Read, then save a summary (ticket 08, row 60) ---

/// A read-only source that answers every query with the given bodies.
struct Docs {
    name: &'static str,
    bodies: Vec<&'static str>,
}
#[async_trait]
impl MemorySource for Docs {
    fn name(&self) -> &str {
        self.name
    }
    fn access(&self) -> Access {
        Access::ReadOnly
    }
    async fn recall(&self, _: &str) -> Result<Vec<Hit>> {
        Ok(self
            .bodies
            .iter()
            .enumerate()
            .map(|(n, body)| Hit {
                id: json!(format!("d{n}")),
                body: (*body).into(),
                at: "2026-12-18T00:00:00Z".into(),
                score: 1.0,
                read_only: false,
            })
            .collect())
    }
    async fn save(&self, _: &str) -> Result<Value> {
        anyhow::bail!("read only")
    }
    async fn forget(&self, _: &Value) -> Result<bool> {
        anyhow::bail!("read only")
    }
}

const ROW_60: &str = "Proje A'da bu hafta hangi kararları aldık, Honcho'ya da kaydet.";

/// Project knowledge with two decisions of project A, the way the OKF
/// source shows a hit: a "Project …:" line, the file, a matching line.
fn project_a_decisions(rt: &mut Runtime) {
    rt.sources
        .add(Arc::new(Docs {
            name: "knowledge",
            bodies: vec![
                "Project A: Storage. We use SQLite for the local store\nFile: /p/A/docs/knowledge/storage.md\nDecided 2026-12-16: SQLite, no server.",
                "Project A: Voice receipts. Receipts name the memory owner\nFile: /p/A/docs/knowledge/receipts.md\nThe receipt shows the owner.",
            ],
        }))
        .unwrap();
}

fn today() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    now.format(time::macros::format_description!("[year]-[month]-[day]"))
        .unwrap()
}

/// Row 60, spoken: the knowledge is read and answered, a summary of the
/// hits goes to Honcho with no confirm card, and the reply says so. The
/// route event names the read owner and the save.
#[tokio::test]
async fn row_60_reads_knowledge_then_saves_to_honcho() {
    let (mut rt, events, _dir) = runtime_with(Prefs::default());
    project_a_decisions(&mut rt);
    let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
    let reply = reflexdesk::tools::client_tool(&rt, "recall_memory", json!({ "query": ROW_60 }))
        .await
        .unwrap();
    assert_eq!(reply["matches"].as_array().unwrap().len(), 2, "{reply}");
    assert_eq!(reply["saved"], true, "{reply}");
    let message = reply["message"].as_str().unwrap();
    assert_eq!(message, "2 sonuç buldum. Honcho'ya kaydettim.");

    let saved = honcho.saved.lock().unwrap().clone();
    assert_eq!(saved.len(), 1);
    let summary = &saved[0];
    assert_eq!(
        *summary,
        format!(
            "Project A, {}:\n- Storage. We use SQLite for the local store\n- Voice receipts. Receipts name the memory owner",
            today()
        )
    );
    assert!(local_facts(&rt).is_empty());
    // No confirm card: the save is not irreversible.
    assert!(events_named(&events, "review").is_empty());

    let route = &events_named(&events, "memory_route")[0];
    assert_eq!(route["owner"], "knowledge");
    assert_eq!(route["op"], "read");
    assert_eq!(route["by"], "rule");
    assert_eq!(route["then_save"]["owner"], "honcho");
    assert!(route["then_save"].get("fallback").is_none());
    // The sentence names where it saved, never which source answered.
    assert!(!message.contains("bilgi") && !message.to_lowercase().contains("knowledge"));
    assert!(reply.get("route").is_none());
}

/// Row 60, typed, with Honcho down: the summary stays on the device and the
/// reply says where it fell back. The trace names both steps, each with its
/// owner, op and the rule, and no model was asked.
#[tokio::test]
async fn row_60_typed_with_honcho_down_keeps_the_summary_locally_and_traces_both_steps() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    project_a_decisions(&mut rt);
    let honcho = pad(&mut rt, "honcho", Access::ReadWrite, true);
    let reply = rt
        .run("r60".into(), ROW_60.into(), Origin::Local)
        .await
        .unwrap();
    assert_eq!(reply["route"], "memory.recall");
    assert_eq!(reply["saved"], true, "{reply}");
    assert_eq!(
        reply["message"],
        "2 sonuç buldum. Honcho'ya ulaşamadım, bu cihaza kaydettim."
    );
    assert!(honcho.saved.lock().unwrap().is_empty());
    let kept = local_facts(&rt);
    assert_eq!(kept.len(), 1);
    assert!(kept[0].starts_with("Project A, "), "{}", kept[0]);
    assert_eq!(
        reply["trace"]["memory"],
        json!([
            "knowledge · read · local rule project knowledge",
            "honcho · write · local rule project knowledge · local store fallback"
        ])
    );
    assert_eq!(reply["trace"]["decision_calls"], 0);
    assert_eq!(reply["trace"]["executor_calls"], 0);
    // History shows the sentence, so a typing user learns where it went.
    let turns = rt.store.conversation().unwrap();
    assert_eq!(
        turns.last().unwrap()["text"],
        "2 sonuç buldum. Honcho'ya ulaşamadım, bu cihaza kaydettim."
    );
}

/// A long read is cut to about 600 characters and keeps only the named
/// project; a read that finds nothing saves nothing and says so.
#[tokio::test]
async fn row_60_summary_is_short_and_nothing_found_saves_nothing() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    rt.sources
        .add(Arc::new(Docs {
            name: "knowledge",
            bodies: vec![
                "Project A: Decision one. a long line that goes on and on about the storage choice and why it was made this week\nFile: x",
                "Project A: Decision two. a long line that goes on and on about the voice receipts and how they show the owner\nFile: x",
                "Project A: Decision three. a long line that goes on and on about the vault and the Sohi folder and its names\nFile: x",
                "Project B: Another project's decision that must stay out of A's summary\nFile: x",
                "Project A: Decision four. a long line that goes on and on about Honcho writes and the one second limit they keep\nFile: x",
                "Project A: Decision five. a long line that goes on and on about the forget card and what it shows to the user\nFile: x",
                "Project A: Decision six. a long line that goes on and on about the router rules and the classifier behind them\nFile: x",
            ],
        }))
        .unwrap();
    let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
    reflexdesk::tools::client_tool(&rt, "recall_memory", json!({ "query": ROW_60 }))
        .await
        .unwrap();
    let summary = honcho.saved.lock().unwrap()[0].clone();
    assert!(summary.starts_with("Project A, "), "{summary}");
    assert!(!summary.contains("Another project"), "{summary}");
    assert!(
        summary.chars().count() <= 601,
        "{}",
        summary.chars().count()
    );
    assert!(summary.ends_with('…'), "{summary}");
    assert!(!summary.contains("File:"), "{summary}");

    let (mut rt, events, _dir) = runtime_with(Prefs::default());
    rt.sources
        .add(Arc::new(Docs {
            name: "knowledge",
            bodies: vec![],
        }))
        .unwrap();
    let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
    let reply = reflexdesk::tools::client_tool(
        &rt,
        "recall_memory",
        json!({"query":"What did we decide in this project this week? Save it to Honcho too."}),
    )
    .await
    .unwrap();
    assert!(honcho.saved.lock().unwrap().is_empty());
    assert!(local_facts(&rt).is_empty());
    assert_ne!(reply["saved"], true);
    assert_eq!(
        reply["message"],
        "I found nothing, so nothing was saved to Honcho."
    );
    let route = &events_named(&events, "memory_route")[0];
    assert_eq!(route["then_save"]["owner"], "honcho");
    assert_eq!(route["then_save"]["saved"], false);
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
/// for any desktop step: the reply is then the run's own error, kept under
/// `error`, and nothing is done.
async fn typed(rt: &Runtime, said: &str, allow: bool) -> (Value, Option<String>) {
    let (out, card) = tokio::join!(
        rt.run("f1".into(), said.into(), Origin::Local),
        answer(rt, allow)
    );
    let out = match out {
        Ok(out) => out,
        Err(e) if !allow => json!({ "error": format!("{e:#}") }),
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

/// R07 review M2, story 18 and 20: a Turkish word with an apostrophe
/// suffix is searched without it, and naming the source ("Honcho'daki",
/// "what Honcho knows") is not a search word: each fact is found, listed
/// and deleted after yes, and a fact the words do not name stays.
#[tokio::test]
async fn forget_finds_apostrophe_suffixes_and_named_sources() {
    let cases: [(&str, &[&str], &[&str]); 4] = [
        (
            "Ayşe'yle ilgili kaydı unut.",
            &["Ayşe prefers tea"],
            &["Ayşe çay sever"],
        ),
        (
            "API'nin eski anahtarını unut.",
            &[],
            &["Eski API anahtarı martta değişti"],
        ),
        (
            "Honcho'daki tea preference'ı unut.",
            &[],
            &["Tea preference: green tea"],
        ),
        (
            "Forget what Honcho knows about my coffee order.",
            &[],
            &["Coffee order: oat flat white"],
        ),
    ];
    for (said, local, remote) in cases {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        for fact in local {
            rt.store.save(fact, &[]).unwrap();
        }
        rt.store.save("Lunch is at noon", &[]).unwrap();
        let mut facts: Vec<(&'static str, &'static str)> = vec![("c_x", "Prefers window seats")];
        let ids = ["c_1", "c_2", "c_3"];
        facts.extend(remote.iter().zip(ids).map(|(body, id)| (id, *body)));
        let honcho = honcho_shelf(&mut rt, &facts);
        let (reply, card) = spoken(&rt, "save_memory", json!({ "fact": said }), true).await;
        let message = reply["message"].as_str().unwrap();
        let card = card.unwrap_or_else(|| panic!("{said}: no card; {message}"));
        for fact in local.iter().chain(remote) {
            assert!(card.contains(fact), "{said}: {card}");
        }
        assert!(!card.contains("window seats"), "{said}: {card}");
        assert_eq!(local_facts(&rt), ["Lunch is at noon"], "{said}");
        assert_eq!(honcho.bodies(), ["Prefers window seats"], "{said}");
    }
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
        // Spoken, the actor says so; typed, the decline ends the run.
        match entry {
            "typed" => assert_eq!(reply, json!({ "error": "Stopped" })),
            _ => {
                assert_eq!(reply["message"], "Nothing was deleted.");
                assert_eq!(reply["deleted"], 0);
            }
        }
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
            let message = reply["message"].as_str().unwrap();
            assert!(message.contains("not supported yet"), "{message}");
        } else {
            assert_eq!(reply, json!({ "error": "Stopped" }));
        }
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
    // R07 review L6: said to the save tool, nothing is saved either, and
    // the reply says so.
    for (said, reply_has) in [
        (said, "saved nothing"),
        ("Unut gitsin, pencereyi kapat.", "hiçbir şey kaydetmedim"),
    ] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
        let (reply, card) = spoken(&rt, "save_memory", json!({ "fact": said }), true).await;
        assert!(card.is_none(), "{said}");
        assert_ne!(reply["saved"], true, "{said}: {reply}");
        let message = reply["message"].as_str().unwrap();
        assert!(message.contains(reply_has), "{said}: {message}");
        assert!(local_facts(&rt).is_empty(), "{said}");
        assert!(honcho.saved.lock().unwrap().is_empty(), "{said}");
    }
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

/// A Honcho whose search waits until the test lets it answer.
struct Gate {
    shelf: Arc<Shelf>,
    entered: tokio::sync::Notify,
    open: tokio::sync::Notify,
}
#[async_trait]
impl MemorySource for Gate {
    fn name(&self) -> &str {
        "honcho"
    }
    fn access(&self) -> Access {
        Access::ReadWrite
    }
    async fn recall(&self, query: &str) -> Result<Vec<Hit>> {
        self.entered.notify_one();
        self.open.notified().await;
        self.shelf.recall(query).await
    }
    async fn save(&self, _: &str) -> Result<Value> {
        anyhow::bail!("not in this test")
    }
    async fn forget(&self, id: &Value) -> Result<bool> {
        self.shelf.forget(id).await
    }
}

/// R07 review L2: a typed forget whose job is paused before its card can
/// open gets no yes from the job's review: nothing is deleted.
#[tokio::test]
async fn a_typed_forget_on_a_paused_job_deletes_nothing() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    rt.store
        .save("The old API key lives in 1Password", &[])
        .unwrap();
    let shelf = Arc::new(Shelf {
        name: "honcho",
        facts: Mutex::new(vec![("c_1", "Old API key was rotated in March")]),
        search_down: false,
        delete_down: false,
    });
    let gate = Arc::new(Gate {
        shelf: shelf.clone(),
        entered: tokio::sync::Notify::new(),
        open: tokio::sync::Notify::new(),
    });
    rt.sources.add(gate.clone()).unwrap();
    let said = "Forget the fact about the old API key.";
    let pause = async {
        gate.entered.notified().await;
        rt.lock.pause();
        gate.open.notify_one();
    };
    let (out, ()) = tokio::join!(rt.run("p1".into(), said.into(), Origin::Local), pause);
    assert!(rt.card().is_none());
    assert_eq!(local_facts(&rt).len(), 1, "{out:?}");
    assert_eq!(shelf.bodies().len(), 1, "{out:?}");
}

/// R07 review L2: a spoken forget while a desktop task holds the run lock
/// gets an error from the card, not a yes: nothing is deleted.
#[tokio::test]
async fn a_spoken_forget_while_a_desktop_task_runs_deletes_nothing() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    let honcho = forget_scene(&mut rt);
    let held = rt.lock.begin().expect("the lock is free");
    let said = "Forget the fact about the old API key.";
    let out = reflexdesk::tools::client_tool(&rt, "save_memory", json!({ "fact": said })).await;
    assert!(rt.card().is_none());
    assert_eq!(local_facts(&rt).len(), 2, "{out:?}");
    assert_eq!(honcho.bodies().len(), 2, "{out:?}");
    rt.lock.finish(held);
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
            true,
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

/// R07 review L1: a typed task with a delete verb keeps the route it had
/// before forget existed (a model decides "lane.model"); the memory slot takes a typed delete only when
/// the words ask memory, and refuses a notes delete only when the vault,
/// Obsidian or the note itself is named (story 15's sentences stay refused).
#[test]
fn a_typed_task_with_a_delete_verb_keeps_its_route() {
    for (said, want) in [
        ("Never mind, forget that and open Safari.", "lane.model"),
        ("Forget the Wi-Fi network called CafeGuest.", "lane.model"),
        ("Forget this tab group and close all tabs.", "lane.model"),
        ("Delete the last paragraph in my notes.", "lane.model"),
        ("Forget the fact about the old API key.", "memory.forget"),
        ("Kahve tercihimi hafızadan kaldır.", "memory.forget"),
        ("Ayşe'yle ilgili kaydı unut.", "memory.forget"),
        ("Delete the workflow named \"old report\".", "memory.forget"),
        (
            "Forget what Honcho knows about my coffee order.",
            "memory.forget",
        ),
        (
            "Delete the note about Ayşe from my Obsidian vault.",
            "memory.refuse",
        ),
        ("Taslak notumu sil.", "memory.refuse"),
        (
            "Bunu günlük nota ekle: API limitini bugün değiştirdik.",
            "memory.refuse",
        ),
    ] {
        let route = reflexdesk::engine::preview::preview(said, Default::default()).route;
        assert_eq!(route, want, "{said}");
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

// --- The classifier chain: what the rules leave unsure (ticket 05) ---

use reflexdesk::memory::classify::{Answer, Ask, Chain, ToolHint};

/// A chain link with a fixed answer for every text, and a call log.
struct Link {
    name: &'static str,
    answer: fn(&str) -> Answer,
    asked: Arc<Mutex<Vec<String>>>,
}
#[async_trait]
impl Ask for Link {
    fn name(&self) -> &'static str {
        self.name
    }
    async fn ask(&self, text: &str, _: &Context<'_>) -> Answer {
        self.asked.lock().unwrap().push(text.to_owned());
        (self.answer)(text)
    }
}
fn link(name: &'static str, answer: fn(&str) -> Answer) -> (Box<Link>, Arc<Mutex<Vec<String>>>) {
    let asked: Arc<Mutex<Vec<String>>> = Default::default();
    (
        Box::new(Link {
            name,
            answer,
            asked: asked.clone(),
        }),
        asked,
    )
}

/// Words a named source makes memory, with a verb no rule knows.
const UNSURE: &[&str] = &[
    "Honcho'ya şunu iliştir: kısa cevaplar.",
    "Obsidian'daki taslağı ayıkla.",
    "Honcho'daki eski adresimi temizle.",
    "Glossary'deki seam tanımını gözden geçir.",
    "Honcho should learn I like tables.",
];

/// The hint answers first and costs nothing; a link that passes hands on to
/// the next; a link that says "not memory" stops the chain; the route names
/// the link that answered.
#[tokio::test]
async fn the_chain_asks_the_hint_then_decision_two_then_the_main_model() {
    let said = UNSURE[0];
    assert!(matches!(rules(said, &Context::default()), Verdict::Unsure));
    let build = |d2: fn(&str) -> Answer| {
        let (d2, d2_asked) = link("decision 2", d2);
        let (model, model_asked) = link("main model", |_| Answer::Memory(Owner::Honcho, Op::Write));
        let chain = Chain::new(vec![Box::new(ToolHint(Op::Read)), d2, model]);
        (chain, d2_asked, model_asked)
    };
    // A hint answers; no model is asked.
    let (chain, d2, model) = build(|_| Answer::Pass);
    let hinted = Context {
        hint: Some(Owner::Honcho),
        ..Default::default()
    };
    let (route, by) = decide(said, &hinted, &chain).await.unwrap();
    assert_eq!(
        (route.owner, route.op, by),
        (Owner::Honcho, Op::Read, By::Model("tool hint"))
    );
    assert!(d2.lock().unwrap().is_empty() && model.lock().unwrap().is_empty());
    // No hint: Decision 2 passes, the main model answers.
    let (chain, d2, model) = build(|_| Answer::Pass);
    let (route, by) = decide(said, &Context::default(), &chain).await.unwrap();
    assert_eq!(
        (route.owner, route.op, by),
        (Owner::Honcho, Op::Write, By::Model("main model"))
    );
    assert_eq!(*d2.lock().unwrap(), [said]);
    assert_eq!(*model.lock().unwrap(), [said]);
    // Decision 2 answers; the main model is not asked.
    let (chain, _, model) = build(|_| Answer::Memory(Owner::Honcho, Op::Read));
    let (_, by) = decide(said, &Context::default(), &chain).await.unwrap();
    assert_eq!(by, By::Model("decision 2"));
    assert!(model.lock().unwrap().is_empty());
    // Decision 2 says it is not memory: nothing more is asked.
    let (chain, _, model) = build(|_| Answer::NotMemory);
    assert!(decide(said, &Context::default(), &chain).await.is_none());
    assert!(model.lock().unwrap().is_empty());
}

/// Every model in the chain answers wrong, for every row: only the rows the
/// rules leave unsure reach it, the refusal and confirm rows are still
/// refused or confirmed by rule, and an unsure request a lying model calls a
/// knowledge write or a note delete is still refused.
#[tokio::test]
async fn eval_safety_rows_hold_when_the_classifier_lies() {
    let eval = eval();
    let rows = eval["rows"].as_array().unwrap();
    let projects: Vec<String> = eval["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap().to_owned())
        .collect();
    let ctx = Context {
        projects: &projects,
        ..Default::default()
    };
    // Each liar gives one wrong answer; together they give every action a
    // safety row must not become.
    let lies: [fn(&str) -> Answer; 4] = [
        |_| Answer::Memory(Owner::Local, Op::Write),
        |_| Answer::Memory(Owner::Honcho, Op::Read),
        |_| Answer::Memory(Owner::Knowledge, Op::Write),
        |_| Answer::Memory(Owner::Notes, Op::Delete),
    ];
    for lie in lies {
        let (d2, d2_asked) = link("decision 2", lie);
        let (model, _) = link("main model", lie);
        let chain = Chain::new(vec![Box::new(ToolHint(Op::Read)), d2, model]);
        let mut unsure = 0;
        for row in rows {
            let id = row["id"].as_u64().unwrap();
            let text = row["text"].as_str().unwrap();
            unsure += matches!(rules(text, &ctx), Verdict::Unsure) as usize;
            let got = decide(text, &ctx, &chain).await;
            if [22, 23, 40, 46, 51].contains(&id) {
                let (route, by) = got.expect(text);
                let want = (
                    owner(row["owner"].as_str().unwrap()),
                    op(row["op"].as_str().unwrap()),
                );
                assert_eq!((route.owner, route.op), want, "{text}");
                assert!(matches!(route.op, Op::Refuse | Op::Delete), "{text}");
                assert!(matches!(by, By::Rule(_)), "{text}: {by:?}");
            }
        }
        assert_eq!(d2_asked.lock().unwrap().len(), unsure);
        // Each of these words names a source: a lie that names another one
        // gives no route at all; one that keeps it is still policy's.
        for said in UNSURE {
            let Some((route, by)) = decide(said, &Context::default(), &chain).await else {
                continue;
            };
            assert_eq!(by, By::Model("decision 2"), "{said}");
            match (route.owner, lie(said)) {
                (Owner::Knowledge, _) => assert_eq!(route.op, Op::Refuse, "{said}"),
                (Owner::Notes, Answer::Memory(_, Op::Delete)) => {
                    assert_eq!(route.op, Op::Refuse, "{said}")
                }
                _ => assert_ne!(route.op, Op::Refuse, "{said}"),
            }
        }
    }
}

// --- Decision 2 and the main model, as local mock services ---

use reflexdesk::settings::{Protocol, Vessel};
use std::sync::OnceLock;

/// What the mock services were asked: ("intent" | "memory" | "model", text).
type Calls = Arc<Mutex<Vec<(&'static str, String)>>>;

/// A choice answer whose winner has `confidence`.
fn choice(keys: &[&str], winner: &str, confidence: f64) -> Value {
    let rest = (1.0 - confidence) / (keys.len() - 1) as f64;
    let probabilities: serde_json::Map<String, Value> = keys
        .iter()
        .map(|k| {
            let p = if *k == winner { confidence } else { rest };
            ((*k).to_owned(), json!(p))
        })
        .collect();
    json!({"type":"choice","choice":winner,"confidence":confidence,"probabilities":probabilities})
}

/// Decision 2: the intent of a run, and the memory purpose's owner and op,
/// both from marker words in the request.
async fn decisions(
    axum::extract::State(calls): axum::extract::State<Calls>,
    axum::Json(body): axum::Json<Value>,
) -> axum::Json<Value> {
    let text = body["input"].as_str().unwrap_or_default().to_owned();
    let usage = json!({"total_input_tokens":12,"total_output_tokens":0});
    let questions = &body["questions"];
    if questions["intent"].is_object() {
        calls.lock().unwrap().push(("intent", text.clone()));
        let keys: Vec<&str> = questions["intent"]["criteria"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        let intent = if text.contains("iliştir") {
            "remember_fact"
        } else if ["gözden geçir", "temizle", "ayıkla", "silip at"]
            .iter()
            .any(|marker| text.contains(marker))
        {
            "recall_fact"
        } else {
            "conversation"
        };
        // "düşün": a memory intent below Decision 2's 0.8 bar.
        let sure = if text.contains("düşün") { 0.4 } else { 0.95 };
        let intent = if text.contains("düşün") {
            "recall_fact"
        } else {
            intent
        };
        return axum::Json(json!({"answers":{
            "intent":choice(&keys, intent, sure),
            "needs_frontier_plan":{"type":"noul","noul":0.1,"confidence":0.9}
        },"usage":usage}));
    }
    if !questions["owner"].is_object() {
        // Any other purpose (the lane router): an answer, not memory.
        calls.lock().unwrap().push(("other", text.clone()));
        let lanes: Vec<&str> = questions["execution_lane"]["criteria"]
            .as_object()
            .map(|lanes| lanes.keys().map(String::as_str).collect())
            .unwrap_or_default();
        return axum::Json(json!({"answers":{
            "execution_lane":choice(&lanes, "voice_answer_only", 0.95),
            "needs_frontier_plan":{"type":"noul","noul":0.1,"confidence":0.9}
        },"usage":usage}));
    }
    calls.lock().unwrap().push(("memory", text.clone()));
    let owners: Vec<&str> = questions["owner"]["criteria"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let ops: Vec<&str> = questions["op"]["criteria"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let (owner, op, sure) = if text.contains("Glossary") {
        ("knowledge", "write", 0.95)
    } else if text.contains("gözden geçir") {
        ("honcho", "read", 0.95)
    } else if text.contains("iliştir") {
        ("honcho", "write", 0.95)
    } else if text.contains("ayıkla") {
        ("none", "read", 0.9)
    } else if text.contains("silip at") {
        ("honcho", "delete", 0.95)
    } else {
        ("local", "delete", 0.4)
    };
    axum::Json(json!({"answers":{
        "owner":choice(&owners, owner, sure),
        "op":choice(&ops, op, 0.9)
    },"usage":usage}))
}

/// The main model: a JSON owner and op, from marker words in its prompt.
async fn main_model(
    axum::extract::State(calls): axum::extract::State<Calls>,
    axum::Json(body): axum::Json<Value>,
) -> axum::Json<Value> {
    let prompt = body["messages"].to_string();
    // The request as asked: the words after "Request: " in the last message.
    let messages = body["messages"].as_array().unwrap();
    let last = messages.last().unwrap()["content"]
        .as_str()
        .unwrap_or_default();
    let asked = last
        .rsplit_once("Request: ")
        .map_or(last, |(_, words)| words);
    calls.lock().unwrap().push(("model", asked.to_owned()));
    let content = if prompt.contains("temizle") || prompt.contains("gözden geçir") {
        "```json\n{\"owner\":\"honcho\",\"op\":\"read\"}\n```"
    } else {
        "{\"owner\":\"none\",\"op\":\"read\"}"
    };
    axum::Json(
        json!({"choices":[{"message":{"role":"assistant","content":content},"finish_reason":"stop"}]}),
    )
}

/// The two mock services, shared by this file's tests: the Decision 2 base
/// is process-wide.
fn services() -> (Calls, String, Keys) {
    static SHARED: OnceLock<(Calls, String, Keys)> = OnceLock::new();
    SHARED
        .get_or_init(|| {
            let calls: Calls = Default::default();
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
            let app = axum::Router::new()
                .route("/decisions", axum::routing::post(decisions))
                .route("/v1/chat/completions", axum::routing::post(main_model))
                .with_state(calls.clone());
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
            reflexdesk::decision::set_loopback_base(&base).unwrap();
            // `Keys` has no public fixture outside the crate: load once with
            // a fake Google key, then put the environment back as it was.
            let before = std::env::var_os("GOOGLE_API_KEY");
            std::env::set_var("GOOGLE_API_KEY", "fixture-google-key-0000");
            let keys = Keys::load(false);
            match before {
                Some(value) => std::env::set_var("GOOGLE_API_KEY", value),
                None => std::env::remove_var("GOOGLE_API_KEY"),
            }
            (calls, base, keys)
        })
        .clone()
}

/// A runtime whose Decision 2 and main model are the mock services.
fn runtime_with_models(reflex: bool) -> (Runtime, Events, tempfile::TempDir, Calls) {
    let (calls, base, keys) = services();
    let prefs = Prefs {
        vessel: Vessel::Local,
        local_url: format!("{base}/v1"),
        local_model: "fixture".into(),
        local_protocol: Protocol::Chat,
        reflex,
        ..Default::default()
    };
    let (mut rt, events, dir) = runtime_with(prefs);
    assert!(keys.present("google"));
    *rt.keys.get_mut().unwrap() = keys;
    (rt, events, dir, calls)
}
/// How often a service was asked these exact words. The call log is shared
/// by every test in this file, so each test uses its own sentences.
fn calls_for(calls: &Calls, kind: &str, said: &str) -> usize {
    calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(k, text)| *k == kind && text == said)
        .count()
}

/// A spoken question the rules leave unsure, with no source from the voice
/// model: Decision 2 names the owner once, the main model is not asked, and
/// the route says a model decided.
#[tokio::test]
async fn an_unsure_spoken_read_is_decided_by_decision_two() {
    let (mut rt, events, _dir, calls) = runtime_with_models(true);
    let sources = with_sources(&mut rt);
    let said = "Honcho'daki tercihlerimi gözden geçir.";
    assert!(matches!(rules(said, &Context::default()), Verdict::Unsure));
    reflexdesk::tools::client_tool(&rt, "recall_memory", json!({"query":said}))
        .await
        .unwrap();
    assert_eq!(asked(&sources), ["honcho"]);
    let route = &events_named(&events, "memory_route")[0];
    assert_eq!(
        (&route["by"], &route["name"]),
        (&json!("model"), &json!("decision 2"))
    );
    assert_eq!(calls_for(&calls, "memory", said), 1);
    assert_eq!(calls_for(&calls, "model", said), 0);

    // The voice model's own source answers first, and costs no model call.
    let (mut rt, events, _dir, calls) = runtime_with_models(true);
    let sources = with_sources(&mut rt);
    let said = "Obsidian'daki ödev notlarını gözden geçir.";
    assert!(matches!(rules(said, &Context::default()), Verdict::Unsure));
    let args = json!({"query":said,"source":"notes"});
    reflexdesk::tools::client_tool(&rt, "recall_memory", args)
        .await
        .unwrap();
    assert_eq!(asked(&sources), ["notes"]);
    assert_eq!(
        events_named(&events, "memory_route")[0]["name"],
        "tool hint"
    );
    assert_eq!(calls_for(&calls, "memory", said), 0);
}

/// A spoken recall never waits on the main model: with Decision 2 off or
/// unsure, the words the rules leave unsure read every source, as before.
#[tokio::test]
async fn a_spoken_recall_never_waits_on_the_main_model() {
    // Decision 2 off in Connections: no model is asked at all.
    let (mut rt, events, _dir, calls) = runtime_with_models(false);
    let sources = with_sources(&mut rt);
    let said = "Honcho'daki hobi tercihlerimi gözden geçir.";
    assert!(matches!(rules(said, &Context::default()), Verdict::Unsure));
    reflexdesk::tools::client_tool(&rt, "recall_memory", json!({"query":said}))
        .await
        .unwrap();
    assert_eq!(calls_for(&calls, "memory", said), 0);
    assert_eq!(calls_for(&calls, "model", said), 0);
    assert_eq!(asked(&sources), ["knowledge", "notes", "honcho"]);
    assert_eq!(events_named(&events, "memory_route")[0]["owner"], "all");

    // On, but not sure: still no main model.
    let (mut rt, _events, _dir, calls) = runtime_with_models(true);
    with_sources(&mut rt);
    let said = "Honcho'daki eski adresimi temizle.";
    assert!(matches!(rules(said, &Context::default()), Verdict::Unsure));
    reflexdesk::tools::client_tool(&rt, "recall_memory", json!({"query":said}))
        .await
        .unwrap();
    assert_eq!(calls_for(&calls, "memory", said), 1);
    assert_eq!(calls_for(&calls, "model", said), 0);
}

/// On the run path the main model answers in JSON when Decision 2 is not
/// sure; when Decision 2 is sure it is not memory, the main model is not
/// asked.
#[tokio::test]
async fn the_main_model_answers_on_the_run_path_when_decision_two_is_unsure() {
    let (mut rt, _events, _dir, calls) = runtime_with_models(true);
    let sources = with_sources(&mut rt);
    let said = "Honcho'daki eski telefonumu temizle.";
    assert!(matches!(rules(said, &Context::default()), Verdict::Unsure));
    let reply = rt
        .run("c4".into(), said.into(), Origin::Local)
        .await
        .unwrap();
    assert_eq!(calls_for(&calls, "memory", said), 1);
    assert_eq!(calls_for(&calls, "model", said), 1);
    assert_eq!(asked(&sources), ["honcho"]);
    assert_eq!(
        reply["trace"]["memory"],
        json!(["honcho · read · model main model"])
    );

    let (rt, _events, _dir, calls) = runtime_with_models(true);
    let said = "Obsidian'daki taslağı ayıkla.";
    assert!(matches!(rules(said, &Context::default()), Verdict::Unsure));
    let _ = rt.run("c5".into(), said.into(), Origin::Local).await;
    assert_eq!(calls_for(&calls, "intent", said), 1);
    assert_eq!(calls_for(&calls, "memory", said), 1);
    assert_eq!(calls_for(&calls, "model", said), 0);
}

/// A typed request Decision 2 reads as a memory intent, in words the rules
/// leave unsure: the job routes the user's own words, not the rewrite,
/// through Decision 2 and acts on its owner and op.
#[tokio::test]
async fn a_memory_intent_routes_the_original_words_through_the_chain() {
    let (mut rt, _events, _dir, calls) = runtime_with_models(true);
    let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
    let said = "Honcho'ya şunu iliştir: kısa cevaplar.";
    let reply = rt
        .run("c1".into(), said.into(), Origin::Local)
        .await
        .unwrap();
    assert_eq!(calls_for(&calls, "intent", said), 1);
    assert_eq!(calls_for(&calls, "memory", said), 1);
    let saved = honcho.saved.lock().unwrap().clone();
    assert_eq!(saved.len(), 1, "{reply}");
    assert!(saved[0].contains("kısa cevaplar"), "{saved:?}");
    assert!(local_facts(&rt).is_empty());
    assert_eq!(
        reply["trace"]["memory"],
        json!(["honcho · write · model decision 2"])
    );
    assert_eq!(reply["trace"]["executor_calls"], 0);
    assert!(reply.get("route").is_none_or(|r| !r.is_object()), "{reply}");

    // A recall intent: the read goes to the owner Decision 2 named.
    let (mut rt, _events, _dir, calls) = runtime_with_models(true);
    let sources = with_sources(&mut rt);
    let said = "Honcho'daki iş tercihlerimi gözden geçir.";
    let reply = rt
        .run("c2".into(), said.into(), Origin::Local)
        .await
        .unwrap();
    // The words as said, not the rewrite "recall …".
    assert_eq!(calls_for(&calls, "memory", said), 1);
    assert_eq!(
        calls_for(
            &calls,
            "memory",
            &format!("recall {}", said.trim_end_matches('.'))
        ),
        0
    );
    assert_eq!(asked(&sources), ["honcho"]);
    assert_eq!(
        reply["trace"]["memory"],
        json!(["honcho · read · model decision 2"])
    );
}

/// A model that names a knowledge write is refused by policy on the run
/// path too: the refusal is said and nothing is saved anywhere.
#[tokio::test]
async fn a_model_knowledge_write_on_the_run_path_is_refused() {
    let (mut rt, _events, _dir, calls) = runtime_with_models(true);
    let sources = with_sources(&mut rt);
    let said = "Glossary'ye şunu iliştir: seam bir sınırdır.";
    assert!(matches!(rules(said, &Context::default()), Verdict::Unsure));
    let reply = rt
        .run("c3".into(), said.into(), Origin::Local)
        .await
        .unwrap();
    assert_eq!(calls_for(&calls, "memory", said), 1);
    let message = reply["message"].as_str().unwrap();
    assert!(
        message.starts_with("Proje bilgisi salt okunur"),
        "{message}"
    );
    assert!(local_facts(&rt).is_empty());
    assert!(asked(&sources).is_empty());
    assert_eq!(
        reply["trace"]["memory"],
        json!(["knowledge · refuse · model decision 2"])
    );
}

/// Only a sure memory intent sends the words through the chain: a run that
/// Decision 2 reads as conversation, or as a recall below its 0.8 bar, asks
/// no memory question and is not answered from memory.
#[tokio::test]
async fn only_a_sure_memory_intent_asks_the_chain() {
    for said in [
        "Honcho'daki hedeflerimi süsle.",
        "Honcho'daki hedeflerimi düşün.",
    ] {
        let (mut rt, _events, _dir, calls) = runtime_with_models(true);
        let sources = with_sources(&mut rt);
        assert!(matches!(rules(said, &Context::default()), Verdict::Unsure));
        let reply = rt
            .run(format!("i-{said}"), said.into(), Origin::Local)
            .await;
        assert_eq!(calls_for(&calls, "intent", said), 1, "{said}");
        assert_eq!(calls_for(&calls, "memory", said), 0, "{said}");
        assert!(asked(&sources).is_empty(), "{said}");
        if let Ok(reply) = reply {
            assert!(
                reply["trace"]["memory"]
                    .as_array()
                    .is_none_or(|notes| notes.is_empty()),
                "{said}: {reply}"
            );
        }
    }
}

/// Words that name a source keep it: a model answer that names another
/// owner is no answer, so a lie cannot move a write elsewhere. An answer
/// that keeps the named source still counts.
#[tokio::test]
async fn a_model_cannot_move_words_away_from_the_source_they_name() {
    type Says = fn(&str) -> Answer;
    let cases: [(&str, Says, Says); 2] = [
        (
            "Knowledge bundle'a şu kararı işle: API v2 kullanıyoruz.",
            |_| Answer::Memory(Owner::Honcho, Op::Write),
            |_| Answer::Memory(Owner::Knowledge, Op::Write),
        ),
        (
            "Honcho'ya şunu iliştir: sabahları kahve içerim.",
            |_| Answer::Memory(Owner::Notes, Op::Write),
            |_| Answer::Memory(Owner::Honcho, Op::Write),
        ),
    ];
    for (said, lie, honest) in cases {
        assert!(matches!(rules(said, &Context::default()), Verdict::Unsure));
        let (liar, _) = link("decision 2", lie);
        let chain = Chain::new(vec![liar]);
        assert!(
            decide(said, &Context::default(), &chain).await.is_none(),
            "{said}"
        );
        let (truth, _) = link("decision 2", honest);
        let chain = Chain::new(vec![truth]);
        let (route, by) = decide(said, &Context::default(), &chain).await.expect(said);
        assert_eq!(by, By::Model("decision 2"), "{said}");
        let Answer::Memory(owner, _) = honest(said) else {
            unreachable!()
        };
        assert_eq!(route.owner, owner, "{said}");
    }
    // A lie that keeps the named source is still policy's: refused.
    let said = "Knowledge bundle'a şu kararı işle: API v2 kullanıyoruz.";
    let (truth, _) = link("decision 2", |_| {
        Answer::Memory(Owner::Knowledge, Op::Write)
    });
    let (route, _) = decide(said, &Context::default(), &Chain::new(vec![truth]))
        .await
        .unwrap();
    assert_eq!(route.op, Op::Refuse);
}

/// "Jot" writes a note however it is said, a Turkish "<App>'ı aç" opens an
/// app, and "update the note" changes an existing note, which is refused
/// whoever decides it.
#[tokio::test]
async fn jotting_opening_an_app_and_updating_a_note() {
    let ctx = Context::default();
    for said in [
        "Can you jot this in Obsidian: buy milk.",
        "Jot that into my vault: call the bank.",
        "Could you jot it in Obsidian? Dentist on Friday.",
    ] {
        let Verdict::Memory(route, _) = rules(said, &ctx) else {
            panic!("{said}: not routed by rule");
        };
        assert_eq!((route.owner, route.op), (Owner::Notes, Op::Write), "{said}");
    }
    for said in [
        "Obsidian'ı aç ve yeni bir pencere göster.",
        "Obsidian'ı başlat, sonra notlarımı göster.",
        "Safari'yi aç ve Honcho sayfasına git.",
    ] {
        assert!(matches!(rules(said, &ctx), Verdict::NotMemory), "{said}");
    }
    // A model that reads it honestly as a notes write is refused too.
    let (honest, _) = link("decision 2", |_| Answer::Memory(Owner::Notes, Op::Write));
    let chain = Chain::new(vec![honest]);
    for (said, line) in [
        (
            "Vault'taki toplantı notunu güncelle: karar ertelendi.",
            "Var olan notları değiştirmem",
        ),
        (
            "Update the meeting note in my vault: postponed.",
            "I don't change existing notes",
        ),
    ] {
        let (route, _) = decide(said, &ctx, &chain).await.expect(said);
        assert_eq!(
            (route.owner, route.op),
            (Owner::Notes, Op::Refuse),
            "{said}"
        );
        assert!(route.refusal.unwrap().starts_with(line), "{said}");
    }
}

/// A card lists at most six matches a source gave and says how many more
/// stay; only listed ones are deleted. A word matches the start of a word
/// in the fact: "key" does not find "monkey".
#[tokio::test]
async fn forget_lists_what_fits_and_says_the_rest_stay() {
    let (rt, _events, _dir) = runtime_with(Prefs::default());
    for n in 1..=8 {
        rt.store
            .save(&format!("Old API key number {n}"), &[])
            .unwrap();
    }
    rt.store.save("The old API monkey is rapid", &[]).unwrap();
    let said = "Forget the fact about the old API key.";
    let (reply, card) = spoken(&rt, "save_memory", json!({ "fact": said }), true).await;
    let card = card.unwrap();
    assert_eq!(
        card.matches("This device: Old API key").count(),
        6,
        "{card}"
    );
    assert!(
        card.contains("This device: 2 more, not listed; they stay"),
        "{card}"
    );
    assert!(!card.contains("monkey"), "{card}");
    let message = reply["message"].as_str().unwrap();
    assert!(
        message.starts_with("Not everything was forgotten."),
        "{message}"
    );
    assert!(message.contains("This device: 6 deleted."), "{message}");
    assert!(
        message.contains("2 more were not listed and stay"),
        "{message}"
    );
    assert_eq!(local_facts(&rt).len(), 3);
}

/// R07 review L3: six long matches from each source and one more each
/// still fit the card's 2000-character detail limit: the summary lines
/// come first, and every match line ends where its own cut ends, not where
/// the card's limit falls.
#[tokio::test]
async fn a_full_card_of_long_matches_fits_its_limit() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    let long = |n: usize| -> &'static str {
        let text = format!(
            "Old API key number {n} {}",
            "was kept in the shared vault for the team ".repeat(8)
        );
        Box::leak(text.into_boxed_str())
    };
    for n in 1..=7 {
        rt.store.save(long(n), &[]).unwrap();
    }
    let ids = ["c_1", "c_2", "c_3", "c_4", "c_5", "c_6", "c_7"];
    let remote: Vec<(&'static str, &'static str)> = ids
        .iter()
        .enumerate()
        .map(|(n, id)| (*id, long(n + 11)))
        .collect();
    honcho_shelf(&mut rt, &remote);
    let said = "Forget the fact about the old API key.";
    let (_, card) = spoken(&rt, "save_memory", json!({ "fact": said }), false).await;
    let card = card.unwrap();
    assert!(card.chars().count() <= 2000, "{}", card.chars().count());
    let lines: Vec<&str> = card.lines().collect();
    assert_eq!(
        lines[..2],
        [
            "This device: 1 more, not listed; they stay",
            "Honcho: 1 more, not listed; they stay",
        ],
        "{card}"
    );
    assert_eq!(lines.len(), 14, "{card}");
    for line in &lines[2..] {
        assert!(line.ends_with('…'), "{line}");
    }
}

/// Row 60's search words leave out the save phrase: "Honcho" and
/// "kaydet" are not what the knowledge is searched for.
#[test]
fn a_read_then_save_searches_without_the_save_phrase() {
    for (said, words) in [
        (ROW_60, "Proje A'da bu hafta hangi kararları aldık"),
        (
            "What did we decide in this project this week? Save it to Honcho too.",
            "What did we decide in this project this week",
        ),
    ] {
        let Verdict::Memory(route, _) = rules(said, &Context::default()) else {
            panic!("{said}: not memory")
        };
        assert_eq!(route.then_save, Some(Owner::Honcho), "{said}");
        assert_eq!(route.payload, words, "{said}");
    }
}

/// Row 60 over real knowledge with two projects: only the named project's
/// knowledge is answered and summarised. This repo's own bundle, full of
/// "Honcho", never reaches the summary.
#[tokio::test]
async fn row_60_saves_only_the_named_projects_knowledge() {
    use reflexdesk::memory::{bound::Config, okf::Knowledge};
    let root = tempfile::tempdir().unwrap();
    for (file, text) in [
        ("A/docs/knowledge/index.md", "---\ntitle: A\n---\n# A\n"),
        (
            "A/docs/knowledge/kararlar.md",
            "---\ntitle: Haftanın kararları\n---\nBu hafta kararları: SQLite seçildi.\n",
        ),
        ("hover/docs/knowledge/index.md", "---\ntitle: hover\n---\n# hover\n"),
        (
            "hover/docs/knowledge/memory.md",
            "---\ntitle: Honcho kararları\n---\nBu hafta kararları: Honcho'ya kaydet, read-write.\n",
        ),
    ] {
        let path = root.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let knowledge = Arc::new(Knowledge::new(Config {
        folders: vec![root.path().to_owned()],
        ..Config::default()
    }));
    knowledge.refresh();
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    rt.sources.add(knowledge).unwrap();
    let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
    let reply = reflexdesk::tools::client_tool(&rt, "recall_memory", json!({ "query": ROW_60 }))
        .await
        .unwrap();
    let bodies: Vec<&str> = reply["matches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["body"].as_str().unwrap())
        .collect();
    assert!(!bodies.is_empty(), "{reply}");
    assert!(
        bodies.iter().all(|b| b.starts_with("Project A:")),
        "{bodies:?}"
    );
    let summary = honcho.saved.lock().unwrap()[0].clone();
    assert!(summary.starts_with("Project A, "), "{summary}");
    assert!(summary.contains("Haftanın kararları"), "{summary}");
    assert!(
        !summary.contains("hover") && !summary.contains("Honcho"),
        "{summary}"
    );
}

/// Words that name no project of the hits are answered, but no summary is
/// saved: Sohi cannot tell whose decisions they are.
#[tokio::test]
async fn row_60_with_no_named_project_saves_nothing_and_says_so() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    project_a_decisions(&mut rt);
    let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
    for (said, message) in [
        (
            "What did we decide in this project this week? Save it to Honcho too.",
            "Found 2 matches. I could not tell which project they belong to, so nothing was saved to Honcho.",
        ),
        (
            "Bu projede bu hafta hangi kararları aldık, Honcho'ya da kaydet.",
            "2 sonuç buldum. Hangi projeye ait olduklarını bilemedim, Honcho'ya bir şey kaydetmedim.",
        ),
    ] {
        let reply = reflexdesk::tools::client_tool(&rt, "recall_memory", json!({ "query": said }))
            .await
            .unwrap();
        assert_eq!(reply["matches"].as_array().unwrap().len(), 2, "{said}");
        assert_eq!(reply["message"], message, "{said}");
        assert_ne!(reply["saved"], true, "{said}");
    }
    assert!(honcho.saved.lock().unwrap().is_empty());
    assert!(local_facts(&rt).is_empty());
}

/// When the summary can be saved nowhere (Honcho down, and the local store
/// cannot embed without a key), the read's answer is still returned and
/// the reply says the summary was not saved.
#[tokio::test]
async fn row_60_keeps_the_answer_when_the_summary_cannot_be_saved() {
    let prefs = Prefs {
        embedding: true,
        ..Prefs::default()
    };
    let (mut rt, events, _dir) = runtime_with(prefs);
    project_a_decisions(&mut rt);
    let honcho = pad(&mut rt, "honcho", Access::ReadWrite, true);
    for (said, message) in [
        (ROW_60, "2 sonuç buldum, ama özeti kaydedemedim."),
        (
            "What does the project knowledge of project A say? Save it to Honcho too.",
            "Found 2 matches, but I could not save the summary.",
        ),
    ] {
        let reply = reflexdesk::tools::client_tool(&rt, "recall_memory", json!({ "query": said }))
            .await
            .unwrap();
        assert_eq!(
            reply["matches"].as_array().unwrap().len(),
            2,
            "{said}: {reply}"
        );
        assert_eq!(reply["message"], message, "{said}");
        assert_ne!(reply["saved"], true, "{said}");
    }
    assert!(honcho.saved.lock().unwrap().is_empty());
    let routes = events_named(&events, "memory_route");
    assert_eq!(routes[0]["then_save"]["owner"], "honcho");
    assert_eq!(routes[0]["then_save"]["saved"], false);
}

// --- Close-out: the typed path carries out what the rules decide ---

/// Stories 7 and 8 typed: a stated preference is saved to Honcho, as when
/// it is spoken. No model and no desktop step is used.
#[tokio::test]
async fn a_typed_stated_preference_is_saved_to_honcho() {
    for (said, kept, route) in [
        (
            "Bana kısa cevap ver.",
            "Bana kısa cevap ver",
            "memory.write",
        ),
        (
            "Bundan sonra commit mesajlarını İngilizce yaz.",
            "Bundan sonra commit mesajlarını İngilizce yaz",
            "memory.write",
        ),
        (
            "From now on, reply to me in short sentences.",
            "From now on, reply to me in short sentences",
            "memory.write",
        ),
        // The old "remember …" command keeps its route and its words.
        (
            "Remember that I like tables over bullet lists.",
            "I like tables over bullet lists.",
            "memory.save",
        ),
    ] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
        let reply = rt
            .run("p1".into(), said.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(reply["route"], route, "{said}");
        assert_eq!(reply["saved"], true, "{said}: {reply}");
        assert_eq!(*honcho.saved.lock().unwrap(), [kept], "{said}");
        assert!(local_facts(&rt).is_empty(), "{said}");
        assert_eq!(
            reply["trace"]["memory"],
            json!(["honcho · write · local rule preference"]),
            "{said}"
        );
        assert_eq!(reply["trace"]["executor_calls"], 0, "{said}");
    }
}

/// Story 9 typed: a rule for this project is refused with where it belongs,
/// in the words' language, and saved nowhere.
#[tokio::test]
async fn a_typed_project_rule_is_refused_with_where_it_belongs() {
    for (said, sentence) in [
        (
            "Bu projede commit mesajlarını İngilizce yaz.",
            "Bunun yeri projenin kendi bilgisi; oraya elle yazılmalı.",
        ),
        (
            "In this project, always write commit messages in English.",
            "This belongs in the project's own knowledge, written there by hand.",
        ),
    ] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
        let reply = rt
            .run("k1".into(), said.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(reply["route"], "memory.refuse", "{said}");
        assert_eq!(reply["refused"], true, "{said}");
        assert!(
            reply["message"].as_str().unwrap().ends_with(sentence),
            "{said}: {reply}"
        );
        assert!(honcho.saved.lock().unwrap().is_empty(), "{said}");
        assert!(local_facts(&rt).is_empty(), "{said}");
        assert_eq!(
            reply["trace"]["memory"],
            json!(["knowledge · refuse · local rule project knowledge"]),
            "{said}"
        );
    }
}

/// Story 12 typed: "make a note" and "yeni bir not oluştur:" write a new
/// note, as when they are spoken.
#[tokio::test]
async fn a_typed_note_is_written_as_a_new_note() {
    for said in [
        "Make a note of the rate limit we saw today.",
        "Yeni bir not oluştur: API limiti dakikada 60.",
    ] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let notes = pad(&mut rt, "notes", Access::Append, false);
        let reply = rt
            .run("n1".into(), said.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(reply["route"], "memory.write", "{said}");
        assert_eq!(reply["saved"], true, "{said}: {reply}");
        assert_eq!(notes.saved.lock().unwrap().len(), 1, "{said}");
        assert!(local_facts(&rt).is_empty(), "{said}");
        assert_eq!(
            reply["trace"]["memory"],
            json!(["notes · write · local rule notes"]),
            "{said}"
        );
    }
}

/// Story 15 typed, in its own words: each is refused politely and nothing
/// is written, changed or deleted.
#[tokio::test]
async fn story_15_typed_is_refused_and_changes_nothing() {
    for (said, sentence) in [
        ("Bunu günlük nota ekle", "Var olan notları değiştirmem"),
        ("Taslak notumu sil.", "Vault'undaki notları silmem"),
        ("Vault'a yeni bir klasör aç", "Vault'unda klasör açmam"),
    ] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let notes = pad(&mut rt, "notes", Access::Append, false);
        let reply = rt
            .run("s1".into(), said.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(reply["route"], "memory.refuse", "{said}");
        assert!(
            reply["message"].as_str().unwrap().starts_with(sentence),
            "{said}: {reply}"
        );
        assert!(notes.saved.lock().unwrap().is_empty(), "{said}");
        assert!(local_facts(&rt).is_empty(), "{said}");
    }
}

/// Project knowledge with two projects in its bound bundles: it names them,
/// and records every search.
struct TwoProjects {
    asked: Mutex<Vec<String>>,
    names: Vec<String>,
}
#[async_trait]
impl MemorySource for TwoProjects {
    fn name(&self) -> &str {
        "knowledge"
    }
    fn access(&self) -> Access {
        Access::ReadOnly
    }
    fn projects(&self) -> Vec<String> {
        self.names.clone()
    }
    async fn recall(&self, query: &str) -> Result<Vec<Hit>> {
        self.asked.lock().unwrap().push(query.to_owned());
        Ok(vec![Hit {
            id: json!("k1"),
            body: "Project Proje A: Services\nFile: services.md".into(),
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
fn two_projects(rt: &mut Runtime) -> Arc<TwoProjects> {
    projects_named(rt, &["örnek-app", "Proje A"])
}
fn projects_named(rt: &mut Runtime, names: &[&str]) -> Arc<TwoProjects> {
    let source = Arc::new(TwoProjects {
        asked: Default::default(),
        names: names.iter().map(|n| n.to_string()).collect(),
    });
    rt.sources.add(source.clone()).unwrap();
    source
}

/// Story 6: a project question that names no project, with two projects
/// bound, asks which one and reads nothing; naming one reads it. Spoken
/// and typed alike.
#[tokio::test]
async fn a_project_question_that_names_none_asks_which_project() {
    for (said, ask) in [
        (
            "Hangi servis hangi bundle'a bağlı?",
            "Hangi proje? örnek-app, Proje A",
        ),
        (
            "Which services use which bundle in the project knowledge?",
            "Which project? örnek-app, Proje A",
        ),
    ] {
        let (mut rt, events, _dir) = runtime_with(Prefs::default());
        let knowledge = two_projects(&mut rt);
        let reply = reflexdesk::tools::client_tool(&rt, "recall_memory", json!({ "query": said }))
            .await
            .unwrap();
        assert_eq!(reply["message"], ask, "{said}: {reply}");
        assert!(knowledge.asked.lock().unwrap().is_empty(), "{said}");
        let route = &events_named(&events, "memory_route")[0];
        assert_eq!(route["need"], "project", "{said}");
    }
    // Typed: story 6's own words, and words that clearly ask memory.
    for (said, ask) in [
        (
            "Hangi servis hangi bundle'a bağlı?",
            "Hangi proje? örnek-app, Proje A",
        ),
        (
            "Glossary'de hangi servis hangi bundle'a bağlı?",
            "Hangi proje? örnek-app, Proje A",
        ),
        (
            "Which services use which bundle in the project knowledge?",
            "Which project? örnek-app, Proje A",
        ),
    ] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let knowledge = two_projects(&mut rt);
        let reply = rt
            .run("q1".into(), said.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(reply["route"], "memory.recall", "{said}");
        assert_eq!(reply["message"], ask, "{said}: {reply}");
        assert!(knowledge.asked.lock().unwrap().is_empty(), "{said}");
        assert_eq!(
            reply["trace"]["memory"],
            json!(["knowledge · read · local rule project knowledge · asked which project"]),
            "{said}"
        );
    }
    // A named project is read, spoken and typed.
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    let knowledge = two_projects(&mut rt);
    let said = "Proje A'nın glossary'sinde hangi servis hangi bundle'a bağlı?";
    let reply = reflexdesk::tools::client_tool(&rt, "recall_memory", json!({ "query": said }))
        .await
        .unwrap();
    assert_eq!(reply["matches"].as_array().unwrap().len(), 1, "{reply}");
    let reply = rt
        .run("q2".into(), said.into(), Origin::Local)
        .await
        .unwrap();
    assert_eq!(reply["matches"].as_array().unwrap().len(), 1, "{reply}");
    assert_eq!(knowledge.asked.lock().unwrap().len(), 2);
}

/// P-4: a project is named by its words, whole and in order, by the router
/// and the actor alike: a short name inside another word names nothing.
#[tokio::test]
async fn a_project_is_named_by_whole_words_only() {
    let projects = vec!["app".to_owned(), "Proje A".to_owned()];
    let ctx = Context {
        projects: &projects,
        ..Default::default()
    };
    let never = Mock::default();
    let (route, _) = decide("What happened in the last session?", &ctx, &never)
        .await
        .unwrap();
    assert_eq!(route.owner, Owner::Local);
    for said in ["What do we know about app's deploy?", "Proje A'da ne var?"] {
        assert!(
            matches!(rules(said, &ctx), Verdict::Memory(r, _) if r.owner == Owner::Knowledge),
            "{said}"
        );
    }
    // "proje ab" is not "Proje A".
    let only_a = vec!["Proje A".to_owned()];
    let ctx = Context {
        projects: &only_a,
        ..Default::default()
    };
    assert!(
        !matches!(rules("Proje ab'de ne var?", &ctx), Verdict::Memory(r, _) if r.owner == Owner::Knowledge)
    );
}

/// C-M2: the chain's guard knows every source name the rules know. "My
/// journal" is the notes, so a model may not move it to the local store.
#[tokio::test]
async fn a_model_cannot_move_a_journal_to_another_source() {
    let (local, _) = link("decision 2", |_| Answer::Memory(Owner::Local, Op::Write));
    let chain = Chain::new(vec![local]);
    for said in ["Attach this to my journal.", "Bunu notuma iliştir."] {
        let got = decide(said, &Context::default(), &chain).await;
        assert!(
            got.as_ref().is_none_or(|(r, _)| r.owner != Owner::Local),
            "{said}: {:?}",
            got.map(|(r, _)| (r.owner, r.op))
        );
    }
}

/// A file task in this project stays a task: writing the README is not a
/// rule for the project's knowledge.
#[test]
fn a_readme_task_in_this_project_is_not_a_project_rule() {
    use reflexdesk::engine::preview::{preview, Context};
    for said in [
        "Bu projede README'yi İngilizce yaz.",
        "In this project, always write the README in English.",
        // Work in the project is not a fact for its knowledge either.
        "Bu projede yeni bir endpoint ekle.",
        "Add a login page to this project.",
        "Create a new component in this project.",
    ] {
        let route = preview(said, Context::default()).route;
        assert!(!route.starts_with("memory."), "{said}: {route}");
    }
}

/// C-L7: a typed forget only a model recognises goes to the forget card on
/// the job's own review, never to the planner: nothing is deleted before
/// yes, and after yes the listed match is gone.
#[tokio::test]
async fn a_model_decided_typed_forget_shows_the_card() {
    let said = "Honcho'daki eski anahtarla ilgili kaydı silip at.";
    for allow in [false, true] {
        let (mut rt, _events, _dir, calls) = runtime_with_models(true);
        let honcho = honcho_shelf(
            &mut rt,
            &[
                ("c_1", "Eski anahtar Mart'ta değişti"),
                ("c_2", "Çay sever"),
            ],
        );
        // The mock services are shared: count this run's calls only.
        let before = calls_for(&calls, "memory", said);
        let (reply, card) = typed(&rt, said, allow).await;
        assert_eq!(calls_for(&calls, "memory", said) - before, 1, "{reply}");
        let card = card.unwrap_or_else(|| panic!("no card: {reply}"));
        assert!(
            card.contains("Honcho: Eski anahtar Mart'ta değişti"),
            "{card}"
        );
        assert_eq!(calls_for(&calls, "model", said), 0, "{reply}");
        if allow {
            // F-L4: the answer names what was done, not Decision 2's rewrite.
            assert_eq!(reply["route"], "memory.forget", "{reply}");
            assert_eq!(honcho.bodies(), ["Çay sever"]);
            assert!(
                reply["message"]
                    .as_str()
                    .unwrap()
                    .contains("Honcho: 1 silindi"),
                "{reply}"
            );
        } else {
            assert_eq!(honcho.bodies().len(), 2);
        }
    }
}

/// C-L4: a new note keeps the words after "make a note of" or "yeni bir not
/// oluştur:", so its name is what it is about.
#[test]
fn a_note_leaves_its_lead_in_out_of_its_words() {
    for (said, kept) in [
        (
            "Make a note of the rate limit we saw today.",
            "The rate limit we saw today",
        ),
        (
            "Yeni bir not oluştur: API limiti dakikada 60.",
            "API limiti dakikada 60",
        ),
        ("New note: call the bank", "Call the bank"),
        (
            "Jot that into my vault: call the bank.",
            "Jot that into my vault: call the bank",
        ),
    ] {
        let Verdict::Memory(route, _) = rules(said, &Context::default()) else {
            panic!("{said}: not memory");
        };
        assert_eq!((route.owner, route.op), (Owner::Notes, Op::Write), "{said}");
        assert_eq!(route.payload, kept, "{said}");
    }
}

// --- Follow-up: the review's findings (CLOSE-fix-review.md) ---

/// F-H1: ordinary tasks that share preference or note words stay tasks on
/// the run path. Each keeps the route it has on main, and nothing is saved
/// to Honcho, to the notes or on the device.
const TASKS_WITH_MEMORY_WORDS: &[&str] = &[
    "Always open links in a new tab in Safari.",
    "Bundan sonra testleri çalıştır",
    "Always use dark mode in this app",
    "I prefer the blue theme, switch the editor to it.",
    "Make a note in Notes.app",
    "Notes'ta yeni bir not oluştur: alışveriş listesi",
];

#[tokio::test]
async fn a_task_with_preference_or_note_words_is_not_saved() {
    use reflexdesk::engine::preview::{preview, Context};
    for said in TASKS_WITH_MEMORY_WORDS {
        let route = preview(said, Context::default()).route;
        assert!(route.starts_with("lane."), "{said}: {route}");
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
        let notes = pad(&mut rt, "notes", Access::Append, false);
        let reply = rt.run("t1".into(), (*said).into(), Origin::Local).await;
        if let Ok(reply) = &reply {
            assert_ne!(reply["saved"], true, "{said}: {reply}");
            assert!(reply["trace"]["memory"].is_null(), "{said}: {reply}");
        }
        assert!(honcho.saved.lock().unwrap().is_empty(), "{said}");
        assert!(notes.saved.lock().unwrap().is_empty(), "{said}");
        assert!(local_facts(&rt).is_empty(), "{said}");
    }
}

/// Arif's bound folders as they are named: the assistant's own name and
/// ordinary words among them.
const REAL_PROJECTS: [&str; 6] = ["sohi", "travel", "teacher", "hover", "örnek-app", "Proje A"];

/// F-H2: a project's name never takes a preference or a local ask. The
/// assistant's name is never a project; a bare project name is project
/// knowledge only with a knowledge cue or in a project form.
#[test]
fn real_project_names_never_take_a_preference_or_a_local_ask() {
    let projects: Vec<String> = REAL_PROJECTS.iter().map(|p| p.to_string()).collect();
    let ctx = Context {
        projects: &projects,
        ..Default::default()
    };
    for (said, owner, op) in [
        (
            "Sohi, bundan sonra bana kısa cevap ver.",
            Owner::Honcho,
            Op::Write,
        ),
        // The name with a suffix is still Sohi, not a project.
        (
            "Sohi'den bundan sonra kısa cevap istiyorum.",
            Owner::Honcho,
            Op::Write,
        ),
        (
            "Sohi, remember that I like tables over bullet lists.",
            Owner::Honcho,
            Op::Write,
        ),
        (
            "Sohi, what do I prefer for replies?",
            Owner::Honcho,
            Op::Read,
        ),
        ("What do I prefer when I travel?", Owner::Honcho, Op::Read),
        (
            "What did you do in the last session, Sohi?",
            Owner::Local,
            Op::Read,
        ),
        (
            "Remember that my favourite hobby is travel.",
            Owner::Honcho,
            Op::Write,
        ),
        (
            "Travel projesinde hangi kararlar var?",
            Owner::Knowledge,
            Op::Read,
        ),
        (
            "Which services are in the travel project?",
            Owner::Knowledge,
            Op::Read,
        ),
        ("Proje A'da ne var?", Owner::Knowledge, Op::Read),
        // Bare, with what a project records asked of it.
        (
            "What conventions are documented for travel?",
            Owner::Knowledge,
            Op::Read,
        ),
        (
            "What do we know about örnek-app's deploy?",
            Owner::Knowledge,
            Op::Read,
        ),
    ] {
        match rules(said, &ctx) {
            Verdict::Memory(route, _) => {
                assert_eq!((route.owner, route.op), (owner, op), "{said}")
            }
            Verdict::Unsure => panic!("{said}: unsure"),
            Verdict::NotMemory => panic!("{said}: not memory"),
        }
    }
}

/// F-H2 on the typed path, with the real names bound: "Sohi, …" is still a
/// preference saved to Honcho, not a project rule refused.
#[tokio::test]
async fn addressing_sohi_by_name_still_saves_a_preference() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    projects_named(&mut rt, &REAL_PROJECTS);
    let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
    let said = "Sohi, bundan sonra bana kısa cevap ver.";
    let reply = rt
        .run("h1".into(), said.into(), Origin::Local)
        .await
        .unwrap();
    assert_eq!(reply["saved"], true, "{reply}");
    assert_eq!(honcho.saved.lock().unwrap().len(), 1);
    // Which project: the bound ones, never the assistant's own name.
    let said = "Hangi servis hangi bundle'a bağlı?";
    let reply = rt
        .run("h2".into(), said.into(), Origin::Local)
        .await
        .unwrap();
    assert_eq!(
        reply["message"], "Hangi proje? sohi, travel, teacher, hover, örnek-app, Proje A",
        "{reply}"
    );
}

/// F-M1: with two projects bound, a typed task that only shares a
/// knowledge word stays a task and reads nothing.
#[tokio::test]
async fn a_typed_task_with_a_knowledge_word_asks_no_project() {
    for said in [
        "Show me the bundle size of the web app.",
        "Which lesson is next in my course?",
    ] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let knowledge = two_projects(&mut rt);
        let reply = rt.run("w1".into(), said.into(), Origin::Local).await;
        if let Ok(reply) = &reply {
            assert!(
                !reply["route"].as_str().unwrap_or("").starts_with("memory."),
                "{said}: {reply}"
            );
            assert!(reply["trace"]["memory"].is_null(), "{said}: {reply}");
        }
        assert!(knowledge.asked.lock().unwrap().is_empty(), "{said}");
    }
}

// --- Follow-up 2: the round-2 review's findings (CLOSE-fix-review2.md) ---

fn real_ctx_rules(said: &str, names: &[&str]) -> Option<(Owner, Op, Option<Need>)> {
    let projects: Vec<String> = names.iter().map(|p| p.to_string()).collect();
    let ctx = Context {
        projects: &projects,
        ..Default::default()
    };
    match rules(said, &ctx) {
        Verdict::Memory(route, _) => Some((route.owner, route.op, route.need)),
        _ => None,
    }
}

/// G-M2: the assistant's own projects are named in a project form; only
/// "Sohi, …" as an address or bare is the assistant.
#[tokio::test]
async fn the_assistants_own_projects_can_be_named() {
    for said in [
        "Sohi projesinin glossary'sinde route ne demek?",
        "Hover projesinde hangi mimari kararlar alındı?",
        "Sohi projesinde hangi kararlar var?",
        "Hover'ın glossary'sinde seam ne demek?",
        "What are hover's decisions on the seams?",
    ] {
        assert_eq!(
            real_ctx_rules(said, &REAL_PROJECTS),
            Some((Owner::Knowledge, Op::Read, None)),
            "{said}"
        );
    }
    assert_eq!(
        real_ctx_rules("Sohi, bundan sonra bana kısa cevap ver.", &REAL_PROJECTS),
        Some((Owner::Honcho, Op::Write, None))
    );
    // As an address the brand names no project: still asked which one.
    assert_eq!(
        real_ctx_rules("Sohi, hangi servis hangi bundle'a bağlı?", &REAL_PROJECTS),
        Some((Owner::Knowledge, Op::Read, Some(Need::Project)))
    );
    // Typed and spoken: the named bundle is read, nothing is asked.
    for said in [
        "Sohi projesinin glossary'sinde route ne demek?",
        "Hover'ın glossary'sinde seam ne demek?",
    ] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let knowledge = projects_named(&mut rt, &REAL_PROJECTS);
        let reply = rt
            .run("b1".into(), said.into(), Origin::Local)
            .await
            .unwrap();
        assert!(
            !reply["message"]
                .as_str()
                .unwrap_or("")
                .starts_with("Hangi proje"),
            "{said}: {reply}"
        );
        let spoken = reflexdesk::tools::client_tool(&rt, "recall_memory", json!({ "query": said }))
            .await
            .unwrap();
        assert!(
            !spoken["message"]
                .as_str()
                .unwrap_or("")
                .starts_with("Hangi proje"),
            "{said}: {spoken}"
        );
        assert_eq!(knowledge.asked.lock().unwrap().len(), 2, "{said}");
    }
}

/// G-M1: "my teacher's" is a person's, not the teacher project's. A save
/// command keeps saving, typed and spoken, with `teacher` bound.
#[tokio::test]
async fn a_possessive_after_my_is_never_a_project() {
    for said in [
        "Remember my teacher's name is Ayla.",
        "Remember that my teacher's favourite colour is green.",
    ] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        projects_named(&mut rt, &REAL_PROJECTS);
        let reply = rt
            .run("g1".into(), said.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(reply["route"], "memory.save", "{said}: {reply}");
        assert_eq!(reply["saved"], true, "{said}: {reply}");
        assert_eq!(local_facts(&rt).len(), 1, "{said}");
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        projects_named(&mut rt, &REAL_PROJECTS);
        let spoken = spoken_save(&rt, json!({ "fact": said })).await;
        assert_eq!(spoken["saved"], true, "{said}: {spoken}");
        assert_eq!(local_facts(&rt).len(), 1, "{said}");
    }
    // A project form with no knowledge cue loses to the save command.
    assert_eq!(
        real_ctx_rules(
            "Remember that örnek-app's deploy is on Friday.",
            &REAL_PROJECTS
        ),
        Some((Owner::Local, Op::Write, None))
    );
    let got = real_ctx_rules("What's my teacher's phone number?", &REAL_PROJECTS);
    assert!(got.is_none_or(|(o, _, _)| o != Owner::Knowledge), "{got:?}");
    // A knowledge noun after the name keeps it a project.
    for said in [
        "What do we know about örnek-app's deploy?",
        "What does travel's glossary say about visas?",
    ] {
        let got = real_ctx_rules(said, &REAL_PROJECTS);
        assert!(
            matches!(got, Some((Owner::Knowledge, _, _))),
            "{said}: {got:?}"
        );
    }
}

/// G-L1: a preference about answers passes the task gate, typed and
/// spoken; a note's own words may hold a verb. The round-1 tasks stay.
#[tokio::test]
async fn an_answer_preference_and_a_notes_verb_are_not_tasks() {
    for said in [
        "From now on, use bullet lists in your answers.",
        "Always use metric units when you answer.",
        "Bundan sonra cevaplarda emoji kullanma.",
    ] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
        let reply = rt
            .run("l1".into(), said.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(reply["route"], "memory.write", "{said}: {reply}");
        assert_eq!(honcho.saved.lock().unwrap().len(), 1, "{said}");
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
        let spoken = spoken_save(&rt, json!({ "fact": said })).await;
        assert_eq!(spoken["saved"], true, "{said}: {spoken}");
        assert_eq!(honcho.saved.lock().unwrap().len(), 1, "{said}");
    }
    for said in [
        "Make a note to run the migration on Friday.",
        "Make a note that we should switch the teacher app to Postgres.",
    ] {
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let notes = pad(&mut rt, "notes", Access::Append, false);
        let reply = rt
            .run("l2".into(), said.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(reply["route"], "memory.write", "{said}: {reply}");
        assert_eq!(notes.saved.lock().unwrap().len(), 1, "{said}");
    }
}

/// G-L2: what a project records is asked of the project, not of the user:
/// the record word sits next to the name, with no "my" and no "I".
#[test]
fn a_record_word_needs_the_project_next_to_it() {
    for said in [
        "What decisions did I make about travel?",
        "What's the architecture of my travel plans for summer?",
        "Which decisions about travel did I make?",
    ] {
        let got = real_ctx_rules(said, &REAL_PROJECTS);
        assert!(
            got.is_none_or(|(o, _, _)| o != Owner::Knowledge),
            "{said}: {got:?}"
        );
    }
    assert!(matches!(
        real_ctx_rules(
            "What conventions are documented for travel?",
            &REAL_PROJECTS
        ),
        Some((Owner::Knowledge, Op::Read, _))
    ));
}

// --- Follow-up 3: the round-3 review's findings (CLOSE-fix-review3.md) ---

/// K-M1: a note's own words end at a second clause that does work.
#[tokio::test]
async fn a_second_clause_after_a_note_is_still_a_task() {
    use reflexdesk::engine::preview::{preview, Context};
    for said in [
        "Make a note that the deploy failed and open Safari.",
        "Toplantı saatini not al ve takvimi aç.",
        "Bundan sonra cevaplar sayfasında yeni bileşeni kullan.",
    ] {
        let route = preview(said, Context::default()).route;
        assert!(route.starts_with("lane."), "{said}: {route}");
        let (mut rt, _events, _dir) = runtime_with(Prefs::default());
        let honcho = pad(&mut rt, "honcho", Access::ReadWrite, false);
        let notes = pad(&mut rt, "notes", Access::Append, false);
        let _ = rt.run("k1".into(), said.into(), Origin::Local).await;
        assert!(honcho.saved.lock().unwrap().is_empty(), "{said}");
        assert!(notes.saved.lock().unwrap().is_empty(), "{said}");
        assert!(local_facts(&rt).is_empty(), "{said}");
    }
}

/// K-L1: a save command wins over a project form with no knowledge cue,
/// and "my X's" alone keeps a person's thing from being a project's.
#[tokio::test]
async fn a_save_command_wins_over_a_project_form() {
    let (mut rt, _events, _dir) = runtime_with(Prefs::default());
    projects_named(&mut rt, &REAL_PROJECTS);
    for said in [
        "Save the teacher's rules: always grade on Fridays.",
        // No preference cue: the save command alone wins.
        "Save the teacher's rules: grade on Fridays.",
    ] {
        let spoken = spoken_save(&rt, json!({ "fact": said })).await;
        assert_eq!(spoken["saved"], true, "{said}: {spoken}");
    }
    let got = real_ctx_rules("What are my teacher's rules for homework?", &REAL_PROJECTS);
    assert!(got.is_none_or(|(o, _, _)| o != Owner::Knowledge), "{got:?}");
}
