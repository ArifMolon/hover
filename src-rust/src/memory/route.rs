//! The memory router: which memory source owns a request, and what to do
//! with it. Pure: words and a context in, a route out. Local rules run first
//! and say "memory", "not memory" or "unsure"; only an unsure request goes to
//! a classifier. A last policy step turns what no source may do into a
//! refusal, whoever decided.
use async_trait::async_trait;
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

/// The memory source a request belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Owner {
    /// What Sohi itself did, saved workflows, facts Sohi stored.
    Local,
    /// A project's OKF knowledge. Read only.
    Knowledge,
    /// Obsidian vaults.
    Notes,
    /// What the user's assistants learned about the user.
    Honcho,
}

impl Owner {
    /// The memory source name, as in `SOURCE_NAMES`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Knowledge => "knowledge",
            Self::Notes => "notes",
            Self::Honcho => "honcho",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Local, Self::Knowledge, Self::Notes, Self::Honcho]
            .into_iter()
            .find(|owner| owner.name() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Read,
    Write,
    Delete,
    Refuse,
}

impl Op {
    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Delete => "delete",
            Self::Refuse => "refuse",
        }
    }
}

/// What a write would make. `Append` and `Folder` change existing notes or
/// the vault's folders, which policy refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Fact,
    Preference,
    Note,
    Append,
    Folder,
    Workflow,
}

/// Something the router must ask before it can act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Need {
    Project,
}

/// Who decided a route: a named local rule or a named model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Rule(&'static str),
    Model(&'static str),
}

impl By {
    /// "local rule preference", "model voice tool".
    pub fn note(self) -> String {
        match self {
            Self::Rule(name) => format!("local rule {name}"),
            Self::Model(name) => format!("model {name}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub owner: Owner,
    pub op: Op,
    pub kind: Kind,
    /// What to search for or save, in the user's words.
    pub payload: String,
    /// A second source read with the owner.
    pub also_read: Option<Owner>,
    /// After the read, a summary is saved here.
    pub then_save: Option<Owner>,
    pub need: Option<Need>,
    /// Read every source, not only the owner: a recall that names none.
    pub everywhere: bool,
}

impl Route {
    /// A route for these words, with the kind and payload the words give.
    pub fn new(owner: Owner, op: Op, text: &str) -> Self {
        let folded = fold(text);
        Self {
            owner,
            op,
            kind: kind(owner, &folded),
            payload: payload(text),
            also_read: None,
            then_save: None,
            need: None,
            everywhere: false,
        }
    }

    /// A read of every source, as recall was before the router.
    pub fn everywhere(text: &str) -> Self {
        Self {
            everywhere: true,
            ..Self::new(Owner::Local, Op::Read, text)
        }
    }
}

pub enum Verdict {
    /// A memory request, and the rule that recognized it.
    Memory(Route, &'static str),
    NotMemory,
    Unsure,
}

/// What the entry point knows besides the words.
#[derive(Clone, Copy, Default)]
pub struct Context<'a> {
    /// Project names the bound folders hold. A named one is project knowledge.
    pub projects: &'a [String],
    /// The previous result, for "remember this".
    pub last_result: Option<&'a str>,
    /// The owner a memory entry point already chose (the voice tool's
    /// `source`). A rule overrides it.
    pub hint: Option<Owner>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Tr,
    En,
}

/// Turkish when the words carry a Turkish letter or a common Turkish word.
pub fn lang(text: &str) -> Lang {
    static TR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[çğışöüÇĞİŞÖÜ]|\b(?:bu|bir|ve|mi|mu|ne|hangi|bana|beni|benim|da|de|nasil|neydi|nedir)\b")
            .unwrap()
    });
    if TR.is_match(&fold(text)) {
        Lang::Tr
    } else {
        Lang::En
    }
}

/// Answers a request the rules are unsure about with an owner and an op, or
/// nothing.
#[async_trait]
pub trait Classifier: Send + Sync {
    fn name(&self) -> &'static str;
    async fn classify(&self, text: &str, ctx: &Context<'_>) -> Option<(Owner, Op)>;
}

/// A classifier that never answers: rules and the entry point's hint only.
pub struct NoModel;

#[async_trait]
impl Classifier for NoModel {
    fn name(&self) -> &'static str {
        "none"
    }
    async fn classify(&self, _: &str, _: &Context<'_>) -> Option<(Owner, Op)> {
        None
    }
}

/// The route for these words, and who decided it. `None` is not memory.
/// Rules first; a hint answers what the rules leave, then the classifier.
pub async fn decide(
    text: &str,
    ctx: &Context<'_>,
    classifier: &dyn Classifier,
) -> Option<(Route, By)> {
    let hinted = || {
        ctx.hint.map(|owner| {
            (
                policy(Route::new(owner, Op::Read, text)),
                By::Model("tool hint"),
            )
        })
    };
    match rules(text, ctx) {
        // A recall that names no source keeps the source the entry point chose.
        Verdict::Memory(route, _) if route.everywhere && ctx.hint.is_some() => hinted(),
        Verdict::Memory(route, rule) => Some((policy(route), By::Rule(rule))),
        Verdict::NotMemory => hinted(),
        Verdict::Unsure => match classifier.classify(text, ctx).await {
            Some((owner, op)) => Some((
                policy(Route::new(owner, op, text)),
                By::Model(classifier.name()),
            )),
            None => hinted(),
        },
    }
}

/// What no source may do becomes a refusal: project knowledge is read only,
/// and notes are only ever added, never changed, removed or reorganised.
pub fn policy(mut route: Route) -> Route {
    let refuse = match (route.owner, route.op) {
        (Owner::Knowledge, Op::Write | Op::Delete) => true,
        (Owner::Notes, Op::Delete) => true,
        (Owner::Notes, Op::Write) => matches!(route.kind, Kind::Append | Kind::Folder),
        _ => false,
    };
    if refuse {
        route.op = Op::Refuse;
        route.then_save = None;
    }
    route
}

/// Lowercase, `İ` and `ı` as `i` (as the notes source matches), one
/// apostrophe, "don't forget" as "remember".
pub fn fold(text: &str) -> String {
    static KEEP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b(?:unutma\w*|don'?t forget|do not forget)\b").unwrap());
    let folded = text
        .to_lowercase()
        .replace('\u{307}', "")
        .replace('ı', "i")
        .replace(['’', '‘', '`'], "'");
    KEEP.replace_all(&folded, "remember").into_owned()
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

/// "Don't remember", "kaydetme": a request not to store something.
static NEGATION: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:don'?t|do not|never|please don'?t) (?:remember|save|store|record|note)\b|\b(?:kaydetme\w*|hatirlama\b|not alma)",
    )
});
static FORGET: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:forget|unut\w*)\b"));
static REMOVE: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:delete|remove|erase|wipe|sil|silin|kaldir)\b"));
/// Something memory holds, for a delete verb that also deletes files.
static MEMORY_THING: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:facts?|memor\w*|hafiza\w*|bilgi\w*|notes?|not|notu\w*|notum\w*|notlar\w*|workflow\w*|akiş\w*|tercih\w*|preferences?)\b",
    )
});
/// "…, Honcho'ya da kaydet": after the read, save a summary there.
static SAVE_TO_HONCHO: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"[,;]?\s*(?:and |also )?(?:honcho'?(?:ya|ye)? da kaydet\w*|save (?:it |this |that |a summary )?(?:to|in) honcho(?: too| as well)?)",
    )
});
static HONCHO: LazyLock<Regex> = LazyLock::new(|| re(r"\bhoncho"));
static KNOWLEDGE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:glossary\w*|lesson\w*|bundle\w*|okf|knowledge (?:base|concepts?|bundles?)|project knowledge|this project|bu proje\w*|belgelen\w*|we decided|karar\w*)",
    )
});
static NOTES: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:obsidian|vault\w*|notlar\w*|notum\w*|notu|nota|günlük not\w*|yeni bir not|(?:a|the|new|my|this) notes?|make a note)\b",
    )
});
static LOCAL: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:workflow\w*|akiş\w*|eylem\w*|\w+(?:d|t)(?:i|u|ü)ğ(?:i|u|ü)n\w*|",
        r"yaptin|çağirdin|çaliştirdin|kaydettin|başlattin|açtin|",
        r"did you do|have you done|you did|you stored|you saved|you ran|",
        r"(?:last|previous) session|son oturum\w*|geçen oturum\w*)\b"
    ))
});
/// Words about who the user is: preferences, habits, the user's name.
static PREFERENCE: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:tercih\w*|prefer\w*|bundan sonra|from now on|always|hep|kalici|aklinda tut\w*|",
        r"keep in mind|genelde|usually|beni|benim ad\w*|my name|about me|hakkimda|",
        r"remember that i|i (?:like|love|hate|want)|do i (?:want|like)|istiyorum|istemiyorum|",
        r"sik sik|bana\b.*\b(?:ver|hitap|yaz|cevap)\w*)\b"
    ))
});
/// Writing and messages: a template note may answer a preference too.
static CONTENT: LazyLock<Regex> = LazyLock::new(|| {
    re(r"\b(?:e-?mails?|mails?|messages?|mesaj\w*|templates?|şablon\w*|tone|ton)\b")
});
static FOLDER: LazyLock<Regex> = LazyLock::new(|| {
    re(r"\b(?:yeni bir klasör|klasör (?:aç|oluştur)\w*|new folder|create (?:a )?folder)")
});
static APPEND: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:ekle\w*|append\w*|add (?:it |this |that )?to)\b|\bgünlük not"));
static WRITE: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:kaydet|kaydeder misin|kaydetsene|kaydedin|kaydedelim|kaydetmeni\w*|remember|hatirla|note that|not al|record|save|store|",
        r"oluştur\w*|create|ekle\w*|append|make a note|aklinda tut\w*|keep in mind)\b"
    ))
});
static READ: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:ara|bak|search|find|look up|read|list\w*|show|özetle|göster|getir|tell me|summari[sz]e)\b",
    )
});
static QUESTION: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\?|^(?:what|which|who|where|when|how|do|does|did|is|are|was|were|can|could|have|has)\b|",
        r"\bm(?:i|u|ü)(?:yim|sin|siniz|yiz|dir|ydi)?\b|",
        r"\b(?:ne|neydi|nedir|neler|hangi\w*|nasil|nerede|nereye|kaç|kim)\b"
    ))
});
/// "Run" reads only a saved workflow; anywhere else it is work to do.
static RUN: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:run|çaliştir\w*)\b"));
/// Files and folders are the file tools' work, not project knowledge or
/// Sohi's history.
static FILES: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:files?|dosya\w*|folders?|klasör\w*|director(?:y|ies)|dizin\w*|repos?|repositor(?:y|ies))\b",
    )
});
/// A request that starts by opening an app is desktop work, whatever it
/// then reads ("Open Notes and …").
static OPEN_APP: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?:please |can you |could you )?(?:open|launch|start|switch to|go to)\b")
});
/// A memory verb with no owner: a model may know where it goes.
static MEMORY_VERB: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:remember|recall|hatirla\w*|kaydet\w*|forget|unut\w*|do you know|what do (?:we|you) know|biliyor musun)\b",
    )
});

/// "I told you …": a recall with no command word in front.
static TOLD: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:i told you|i said to you|ben sana (?:ne )?söyle\w*)\b"));
/// A source named as the place to look: "Honcho'daki", "in my vault",
/// "notlarımda", "the glossary". Naming a source this way is a clear ask.
static SOURCE: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:(?:in|from|on|through) (?:my |the |your )?(?:obsidian|vault|honcho|notes)|",
        r"my (?:obsidian|vault|notes)|(?:honcho|obsidian|vault)'?(?:da|de|ta|te|daki|deki|taki|teki|dan|den|tan|ten|ya|ye|um|umda|unda|unu)|",
        r"notlar(?:im|ima|imi|imda|imdan|imdaki)|notum\w*|glossary\w*|knowledge (?:base|bundles?|concepts?)|project knowledge)\b"
    ))
});
/// Words that clearly ask memory: a memory verb, Sohi's own past saves and
/// sessions, or a source named as the place to look.
static CLEAR: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:recall|remember|remind me|hatirla\w*|what do you (?:know|remember) about|",
        r"kaydettiğim\w*|kaydettiklerim\w*|kaydettiğin\w*|kaydettin\w*|you (?:stored|saved|remembered)|",
        r"(?:last|previous) session|son oturum\w*|geçen oturum\w*|in (?:my |your )?memory|hafiza\w*|",
        r"saved (?:facts?|memories|workflows?)|i told you|i said to you)\b"
    ))
});

/// Whether the words clearly ask memory. A typed request or a task opens
/// the memory slot only then; a memory tool is already a memory request.
pub fn clear(text: &str) -> bool {
    let folded = fold(text);
    CLEAR.is_match(&folded) || SOURCE.is_match(&folded)
}

/// A question about saved workflows, which the workflow list answers.
pub fn lists_workflows(text: &str) -> bool {
    match rules(text, &Context::default()) {
        Verdict::Memory(route, _) => {
            route.owner == Owner::Local
                && route.op == Op::Read
                && route.kind == Kind::Workflow
                && !RUN.is_match(&fold(text))
        }
        _ => false,
    }
}

/// The owner the words name, and the rule that saw it.
fn named_owner(folded: &str, ctx: &Context) -> Option<(Owner, &'static str)> {
    let project = ctx
        .projects
        .iter()
        .map(|p| fold(p))
        .any(|p| !p.is_empty() && folded.contains(&p));
    if HONCHO.is_match(folded) {
        Some((Owner::Honcho, "honcho"))
    } else if KNOWLEDGE.is_match(folded) || project {
        Some((Owner::Knowledge, "project knowledge"))
    } else if NOTES.is_match(folded) || FOLDER.is_match(folded) && folded.contains("vault") {
        Some((Owner::Notes, "notes"))
    } else if LOCAL.is_match(folded) {
        Some((Owner::Local, "own history"))
    } else if PREFERENCE.is_match(folded) {
        Some((Owner::Honcho, "preference"))
    } else {
        None
    }
}

/// Write, read or neither, from the verbs and the question form. A stated
/// preference with no verb ("Bana kısa cevap ver.") is a write.
fn op(folded: &str, owner: Owner, rule: &str) -> Option<Op> {
    if WRITE.is_match(folded) || FOLDER.is_match(folded) {
        Some(Op::Write)
    } else if matches!(owner, Owner::Knowledge | Owner::Local) && FILES.is_match(folded) {
        None
    } else if READ.is_match(folded)
        || QUESTION.is_match(folded)
        || owner == Owner::Local && RUN.is_match(folded)
    {
        Some(Op::Read)
    } else if owner == Owner::Honcho && rule == "preference" {
        Some(Op::Write)
    } else {
        None
    }
}

fn kind(owner: Owner, folded: &str) -> Kind {
    match owner {
        Owner::Notes if FOLDER.is_match(folded) => Kind::Folder,
        Owner::Notes if APPEND.is_match(folded) => Kind::Append,
        Owner::Notes => Kind::Note,
        Owner::Honcho => Kind::Preference,
        Owner::Local if folded.contains("workflow") || folded.contains("akiş") => Kind::Workflow,
        _ => Kind::Fact,
    }
}

/// What to search for: the words after "recall" or "what did I tell you
/// about", else the request without its end mark.
fn payload(text: &str) -> String {
    match command(text) {
        Some((_, words)) => words.to_owned(),
        _ => text
            .trim()
            .trim_end_matches(['?', '.', '!'])
            .trim()
            .to_owned(),
    }
}

/// The local rules. Order: a negation, a delete, an owner the words name,
/// then the old "remember …" and "recall …" commands, then a memory verb
/// with no owner (unsure). Anything else is not memory.
pub fn rules(text: &str, ctx: &Context) -> Verdict {
    let folded = fold(text);
    if NEGATION.is_match(&folded) {
        return Verdict::NotMemory;
    }
    let deleting =
        FORGET.is_match(&folded) || REMOVE.is_match(&folded) && MEMORY_THING.is_match(&folded);
    if deleting {
        let (owner, rule) = named_owner(&folded, ctx).unwrap_or((Owner::Local, "forget"));
        let mut route = Route::new(owner, Op::Delete, text);
        if owner == Owner::Local && rule == "forget" {
            // A fact may live in Sohi's store or in Honcho: search both.
            route.also_read = Some(Owner::Honcho);
        }
        return Verdict::Memory(route, "delete");
    }
    // "Recall …", "do you remember …", "I told you …" with no source named
    // read every source, as before the router.
    let recalls = matches!(command(text), Some((false, _))) || TOLD.is_match(&folded);
    if recalls && !SOURCE.is_match(&folded) && !HONCHO.is_match(&folded) {
        return Verdict::Memory(Route::everywhere(text), "recall command");
    }
    // "Read this, and save it to Honcho too": route the read, save after.
    let save_after = SAVE_TO_HONCHO.find(&folded);
    let rest = match save_after {
        Some(m) => format!("{}{}", &folded[..m.start()], &folded[m.end()..]),
        None => folded.clone(),
    };
    if let Some((owner, rule)) = named_owner(&rest, ctx) {
        if let Some(op) =
            op(&rest, owner, rule).filter(|&op| !(op == Op::Read && OPEN_APP.is_match(&rest)))
        {
            let mut route = Route::new(owner, op, text);
            if op == Op::Read {
                if save_after.is_some() && owner != Owner::Honcho {
                    route.then_save = Some(Owner::Honcho);
                }
                if owner == Owner::Honcho && rule == "preference" && CONTENT.is_match(&rest) {
                    route.also_read = Some(Owner::Notes);
                }
            }
            return Verdict::Memory(route, rule);
        }
        return Verdict::NotMemory;
    }
    match command(text) {
        Some((true, _)) => {
            return Verdict::Memory(Route::new(Owner::Local, Op::Write, text), "save command")
        }
        Some((false, _)) => return Verdict::Memory(Route::everywhere(text), "recall command"),
        None => {}
    }
    if MEMORY_VERB.is_match(&folded) {
        Verdict::Unsure
    } else {
        Verdict::NotMemory
    }
}

/// The old local memory commands, still the run path's save. `Some((true, text))` saves, `Some((false, query))`
/// recalls. Case and lead-ins do not matter. "Remember how you did that" is a
/// workflow command and is handled before this.
pub fn command(goal: &str) -> Option<(bool, &str)> {
    static RECALL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)^(?:recall|what did i (?:tell|say to) you about|what do you (?:remember|know) about|",
            r"do you remember(?: what i (?:said|told you) about)?|remind me (?:what i said )?about)\s+(?P<q>.+)$"
        ))
        .unwrap()
    });
    let text = crate::utterance::lead(goal);
    let head = text.get(..9).unwrap_or_default();
    if head.eq_ignore_ascii_case("remember ") {
        let rest = text[9..].trim_start();
        // "Remember when ...", "remember how you did that" and similar are
        // reminiscence or workflow requests. Leave them to the classifier.
        let first = rest
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if matches!(
            first.as_str(),
            "how" | "when" | "where" | "why" | "what" | "who" | "if" | "whether" | "back"
        ) {
            return None;
        }
        let rest = if rest
            .get(..5)
            .is_some_and(|w| w.eq_ignore_ascii_case("that "))
        {
            rest[5..].trim_start()
        } else {
            rest
        };
        return (!rest.is_empty()).then_some((true, rest));
    }
    let found = RECALL.captures(text)?;
    let query = found
        .name("q")?
        .as_str()
        .trim_end_matches(['?', '.', '!'])
        .trim();
    (!query.is_empty()).then_some((false, query))
}
