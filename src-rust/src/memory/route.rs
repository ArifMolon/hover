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
    /// The language the words were said in, for what Sohi says back.
    pub lang: Lang,
    /// For a refusal: why, and where the thing belongs instead.
    pub refusal: Option<&'static str>,
}

impl Route {
    /// A route for these words, with the kind and payload the words give.
    pub fn new(owner: Owner, op: Op, text: &str) -> Self {
        let folded = unquote(&fold(text));
        Self {
            owner,
            op,
            kind: kind(owner, &folded),
            payload: if owner == Owner::Notes && op == Op::Write {
                note_words(text)
            } else {
                payload(text)
            },
            also_read: None,
            then_save: None,
            need: None,
            everywhere: false,
            lang: lang(text),
            refusal: None,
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
    /// The owner a memory entry point already chose (the voice tool's
    /// `source`). A rule overrides it.
    pub hint: Option<Owner>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Tr,
    En,
}

/// Turkish when more words outside quotes look Turkish than English. A
/// word looks Turkish with a Turkish letter, a common Turkish word or a
/// Turkish ending; one name ("örnek-app", "Kadıköy") does not outweigh an
/// English sentence.
pub fn lang(text: &str) -> Lang {
    static TR: LazyLock<Regex> = LazyLock::new(|| {
        re(concat!(
            r"[çğışöü]|^(?:bu|bir|ve|mi|mu|mü|ne|hangi|bana|beni|benim|da|de|nasil|neydi|nedir|",
            r"sil|ara|bak|kaydet|ekle|listele|getir)$|\w{2,}(?:umu|unu|lari|leri)$|",
            r"'(?:da|de|ta|te|dan|den|tan|ten|a|e|ya|ye|i|u|in|un|nin|nun|ki|lar|ler)\w*$"
        ))
    });
    static EN: LazyLock<Regex> = LazyLock::new(|| {
        re(concat!(
            r"^(?:the|a|an|my|your|our|to|of|in|on|for|about|that|this|these|is|are|was|were|",
            r"what|which|do|does|did|i|you|we|it|from|with|and|or|me|called|named|please|can|how|",
            r"when|where|all|any|be|have|has)$"
        ))
    });
    let lower = unquote(&text.to_lowercase().replace('\u{307}', ""));
    let words = lower.split(|c: char| !(c.is_alphanumeric() || matches!(c, '\'' | '’' | '-')));
    let (mut tr, mut en) = (0, 0);
    for word in words.filter(|w| !w.is_empty()) {
        if TR.is_match(word) {
            tr += 1;
        } else if EN.is_match(word) {
            en += 1;
        }
    }
    if tr > en {
        Lang::Tr
    } else {
        Lang::En
    }
}

/// The words without quoted spans: a quoted title or code ("'remember me'")
/// is what the request is about, not what it asks.
fn unquote(text: &str) -> String {
    static QUOTED: LazyLock<Regex> =
        LazyLock::new(|| re(r#"(?:^|\s)(?:'[^'\n]*'|"[^"\n]*"|`[^`\n]*`|“[^”\n]*”|‘[^’\n]*’)"#));
    QUOTED.replace_all(text, " ").into_owned()
}

/// Answers a request the rules are unsure about with an owner and an op, or
/// nothing.
#[async_trait]
pub trait Classifier: Send + Sync {
    fn name(&self) -> &'static str;
    async fn classify(&self, text: &str, ctx: &Context<'_>) -> Option<(Owner, Op)>;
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
/// The refusal says where the thing belongs instead.
pub fn policy(mut route: Route) -> Route {
    use Lang::{En, Tr};
    let refusal = match (route.owner, route.op, route.kind, route.lang) {
        // A fact or decision: Sohi can keep it elsewhere.
        (Owner::Knowledge, Op::Write, Kind::Fact, En) => Some(
            "Project knowledge is read only, so I can't record this there. I can save it in my own memory or in Honcho instead.",
        ),
        (Owner::Knowledge, Op::Write, Kind::Fact, Tr) => Some(
            "Proje bilgisi salt okunur, bunu oraya kaydedemem. İstersen kendi hafızama ya da Honcho'ya kaydedebilirim.",
        ),
        (Owner::Knowledge, Op::Delete, _, En) => Some(
            "Project knowledge is read only, so I don't delete from it. You can remove it by hand in the project's own knowledge.",
        ),
        (Owner::Knowledge, Op::Delete, _, Tr) => Some(
            "Proje bilgisi salt okunur, oradan silmem. Projenin kendi bilgisinden elle kaldırabilirsin.",
        ),
        // A rule for the project: it is written there by hand.
        (Owner::Knowledge, Op::Write, _, En) => Some(
            "Project knowledge is read only. This belongs in the project's own knowledge, written there by hand.",
        ),
        (Owner::Knowledge, Op::Write, _, Tr) => Some(
            "Proje bilgisi salt okunur. Bunun yeri projenin kendi bilgisi; oraya elle yazılmalı.",
        ),
        (Owner::Notes, Op::Delete, _, En) => Some(
            "I don't delete notes from your vault. You can delete it in Obsidian yourself.",
        ),
        (Owner::Notes, Op::Delete, _, Tr) => {
            Some("Vault'undaki notları silmem. Notu Obsidian'da kendin silebilirsin.")
        }
        (Owner::Notes, Op::Write, Kind::Append, En) => Some(
            "I don't change existing notes. I can write this as a new note in the Sohi folder instead.",
        ),
        (Owner::Notes, Op::Write, Kind::Append, Tr) => Some(
            "Var olan notları değiştirmem. İstersen bunu Sohi klasöründe yeni bir not olarak yazabilirim.",
        ),
        (Owner::Notes, Op::Write, Kind::Folder, En) => Some(
            "I don't create folders in your vault; new notes go to the Sohi folder. You can create the folder in Obsidian.",
        ),
        (Owner::Notes, Op::Write, Kind::Folder, Tr) => Some(
            "Vault'unda klasör açmam; yeni notlar Sohi klasörüne gider. Klasörü Obsidian'da kendin açabilirsin.",
        ),
        _ => None,
    };
    if refusal.is_some() {
        route.op = Op::Refuse;
        route.then_save = None;
        route.refusal = refusal;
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
        r"\b(?:don'?t|do not|never|please don'?t) (?:remember|save|store|record|note|delete|remove|erase)\b|\b(?:kaydetme\w*|hatirlama\b|not alma|silme\b)",
    )
});
/// "Forget it, just close the window.": a forget whose only object is
/// "it" or "that" is a figure of speech, not a request to delete.
static BARE_FORGET: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^{LEAD_IN}(?:forget (?:it|that|about it|about that)|unut (?:onu|bunu|şunu|gitsin)|unut)\b\s*(?:[,.;!—–-]|$)"
    ))
});
/// "Oh, never mind, …": filler before a forget that brushes something off.
/// Shared with the actor's `brushed_off`, so both see the same openings.
pub(crate) const LEAD_IN: &str =
    r"(?:(?:oh|ok|okay|well|just|never mind|neyse|tamam|boşver)[ ,]+)*";
static FORGET: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:forget|unut\w*)\b"));
static REMOVE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:delete|remove|erase|wipe|purge|get rid of|sil|sil(?:in|er|ebilir|mek)\w*|kaldir\w*|temizle\w*)\b",
    )
});
/// "Remember to save my work": an instruction for the task, not a fact.
static REMIND_TO: LazyLock<Regex> = LazyLock::new(|| re(r"\bremember to \w+"));
/// Something memory holds, for a delete verb that also deletes files.
static MEMORY_THING: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:facts?|memor\w*|hafiza\w*|bilgi\w*|notes?|not'\w*|notu\w*|notum\w*|notlar\w*|workflow\w*|akiş\w*|tercih\w*|preferences?|glossary\w*|lesson\w*|bundle\w*|okf|concepts?)\b",
    )
});
/// "…, Honcho'ya da kaydet": after the read, save a summary there.
static SAVE_TO_HONCHO: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"[,;]?\s*(?:and |also )?(?:honcho'?(?:ya|ye)? da kaydet\w*|save (?:it |this |that |a summary )?(?:to|in) honcho(?: too| as well)?)",
    )
});
/// The same phrase in the words as said (any case, either apostrophe).
static SAVE_PHRASE: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        "(?i){}",
        SAVE_TO_HONCHO.as_str().replace('\'', "['’]")
    ))
});
static HONCHO: LazyLock<Regex> = LazyLock::new(|| re(r"\bhoncho"));
static KNOWLEDGE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:glossary\w*|lesson\w*|bundle\w*|okf|knowledge (?:base|concepts?|bundles?)|project knowledge|this project|bu proje\w*|belgelen\w*|we decided|karar\w*)",
    )
});
/// Notes named as things: the vault, a note, my notes, any case of "not".
static NOTES: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:obsidian|vault\w*|journal|notlar\w*|notum\w*|notu\w*|notun\w*|nota|notta|nottan|",
        r"günlük not\w*|yeni (?:bir )?not|(?:a|the|new|my|this|that|your) (?:[\w-]+ )?notes?)\b"
    ))
});
/// Taking a note with no note named: weaker than a preference cue ("I
/// always want X. Note that.").
static NOTE_VERB: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:make a note|take a note|jot down|note down|not al\w*|not et\w*)\b"));
static LOCAL: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:workflow\w*|akiş\w*|eylem\w*|\w+(?:d|t)(?:i|u|ü)ğ(?:i|u|ü)n\w*|",
        r"yaptin|çağirdin|çaliştirdin|çaliştin|kaydettin|başlattin|açtin|ettin|kurdun|gönderdin|sildin|",
        r"yazdin|okudun|değiştirdin|buldun|bitirdin|oluşturdun|",
        r"did you do|have you done|you did|you stored|you saved|you ran|you started|you opened|",
        r"(?:you (?:were|have been|had been)|were you|have you been) \w+ing|what have you|",
        r"(?:last|previous) session|son oturum\w*|geçen oturum\w*)\b"
    ))
});
/// Words about who the user is: preferences, habits, the user's name.
static PREFERENCE: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:tercih\w*|prefer\w*|bundan sonra|from now on|always|hep|kalici|aklinda tut\w*|",
        r"keep in mind|genelde|usually|beni|benim ad\w*|my name|about me|hakkimda|",
        r"remember that i|i (?:like|love|hate|want|enjoy|dislike)|do i (?:want|like|love|hate|enjoy)|",
        r"am i (?:a|an|more of a)|my favou?rite\w*|en sevdiğim\w*|istiyorum|istemiyorum|isterim|istemem|",
        r"(?:sev|beğen)(?:iyor|ir|er|mez|mem|diğ)\w*|hoşlan\w*|",
        r"her zaman|asla|sik sik|bana\b.*\b(?:ver|hitap|yaz|cevap)\w*)\b"
    ))
});
/// The user as the one who does it: "I", "ben", a first-person verb.
static SELF: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:i|ben|\w+(?:iyorum|uyorum|üyorum|irim|erim|arim|urum|ürüm))\b"));
/// "Daha çok sabah mı çalışırım": a leaning, when the user is the subject.
static LEANING: LazyLock<Regex> = LazyLock::new(|| {
    re(r"\b(?:daha çok|more often|rather|genellikle|çoğunlukla|mostly|typically|tend to)\b")
});
/// A fact about the user asked of memory: "Adımı biliyor musun?"
static PERSONAL: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:adim\w*|ismim\w*|doğum günüm\w*|yaşim\w*)\b.*\b(?:bil|hatirl)\w*"));
/// A standing instruction on how to work: "always", "bundan sonra", or a
/// language to write in.
static INSTRUCTION: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:always|never|from now on|bundan sonra|hep|her zaman|asla|artik)\b|",
        r"\b(?:ingilizce|türkçe|in english|in turkish)\b.*\b(?:yaz\w*|kullan\w*|write|reply|cevap\w*)"
    ))
});
/// Writing and messages: a template note may answer a preference too.
static CONTENT: LazyLock<Regex> = LazyLock::new(|| {
    re(r"\b(?:e-?mails?|mails?|messages?|mesaj\w*|templates?|şablon\w*|tone|ton)\b")
});
/// A new folder: a folder word and a making word, in either order.
static FOLDER: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:klasör|folder)\w*\b.*\b(?:aç|oluştur|yarat|create|make|add)\w*|",
        r"\b(?:yeni bir|new|create (?:a )?|make (?:a )?)\s*(?:klasör|folder)"
    ))
});
/// A change to a note that exists: add to it, update or edit it. The
/// change is named before any colon, so dictated text after one is not it.
static APPEND: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:ekle\w*|append\w*|add (?:it |this |that )?to)\b|\bgünlük not|",
        r"\bnot\w*\b[^:]*\b(?:güncelle|düzenle|değiştir)\w*|",
        r"\b(?:update|edit|change)\w* (?:the |my |this |that |your )?(?:[\w-]+ )?notes?\b"
    ))
});
static WRITE: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:kaydet|kaydeder misin|kaydetsene|kaydedin|kaydedelim|kaydetmeni\w*|remember|hatirla|note that|not al|record|save|store|",
        r"oluştur\w*|create|ekle\w*|append|make a note|take a note|aklinda tut\w*|keep in mind|",
        r"write down|jot(?:s|ted|ting)?|note down|not et\w*|write (?:a |an )?(?:new )?note|not(?:u|unu)? yaz\w*|",
        r"add (?:a |an )?(?:new )?(?:[\w-]+ )?(?:entry|item|madde\w*)|",
        r"(?:add|put|write|log)\b[^.?!]*\b(?:to|in|into) (?:the |my |our |this )?(?:project |proje )?",
        r"(?:glossary|lessons?|knowledge|bundle|notes?|journal|vault|memory))\b"
    ))
});
/// "Which workflows did I save?": a question about a past save is a read.
static PAST_SAVE: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:did|have|has) (?:i|you|we) (?:\w+ )?(?:save|store|record|note|remember|add|create)\w*|",
        r"\b(?:i|we) (?:saved|stored|recorded|noted|added|created)\b"
    ))
});
/// "Yeni not: …", "Yeni bir not oluştur: …", "New note: …": a note
/// dictated after a colon.
static NEW_NOTE: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:yeni (?:bir )?not|new note)\b[^:.!?\n]{0,24}:"));
/// A memory write with no source named: kept in Sohi's own store. "Save",
/// "record" and a bare "kaydet" are left out: they are mostly files and work.
static KEEP_VERB: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:remember|hatirla|keep in mind|aklinda tut\w*|(?:bunu|şunu|this|that) (?:kaydet|store)\w*)\b",
    )
});
static READ: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:ara|bak|bul\w*|incele\w*|tara|kontrol et\w*|search|find|look (?:up|through|in|into|at|for)|go through|pull up|bring up|dig up|fetch|check|browse|read|list\w*|show|özetle|göster|getir|tell me|summari[sz]e)\b",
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
        r"\b(?:files?|dosya\w*|readme\w*|folders?|klasör\w*|director(?:y|ies)|dizin\w*|repos?|repositor(?:y|ies)|pdf|screenshots?|desktop|masaüst\w*|downloads|indirilenler\w*)\b",
    )
});
/// A request that starts by opening an app is desktop work, whatever it
/// then asks ("Open Notes and …").
static OPEN_APP: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"^(?:please |can you |could you )?(?:open|launch|start|switch to|go to)\b|",
        // "Obsidian'ı aç", "Safari'yi başlat": a named app, opened.
        r"^(?:lütfen )?[\w.-]+'(?:i|u|ü|yi|yu|yü) (?:aç|başlat)\b"
    ))
});
/// A memory source named outright: files in it are still memory.
static MEMORY_PLACE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:obsidian|vault\w*|honcho\w*|memory|hafiza\w*|glossary\w*|lesson\w*|bundle\w*|knowledge|workflow\w*)",
    )
});
/// Each outside source as named by its name, not by a cue like "this
/// project". The classifier chain's guard (`named_sources`), the run path's
/// refusal and forget gates and `NAMED_SOURCE` use it; `named_owner` keeps
/// its own cues (`HONCHO`, `KNOWLEDGE`, `NOTES`). Not the seam's
/// `memory::SOURCE_NAMES`, which names the sources the recall tool takes.
const OWNER_NAMES: [(Owner, &str); 3] = [
    (Owner::Honcho, r"honcho\w*"),
    (
        Owner::Notes,
        r"obsidian|vault\w*|journal|notes?|notlar\w*|notum\w*|notu\w*|nota",
    ),
    (
        Owner::Knowledge,
        r"glossary\w*|lesson\w*|bundle\w*|okf|knowledge",
    ),
];
static NAMED: LazyLock<Vec<(Owner, Regex)>> = LazyLock::new(|| {
    OWNER_NAMES
        .iter()
        .map(|(owner, names)| (*owner, re(&format!(r"\b(?:{names})\b"))))
        .collect()
});
/// A memory source named by its name, or Sohi's own memory and workflows.
static NAMED_SOURCE: LazyLock<Regex> = LazyLock::new(|| {
    let names: Vec<&str> = OWNER_NAMES.iter().map(|(_, names)| *names).collect();
    re(&format!(
        r"\b(?:{}|memory|hafiza\w*|workflow\w*)\b",
        names.join("|")
    ))
});

/// The outside sources the words name by their names.
pub fn named_sources(text: &str) -> Vec<Owner> {
    let folded = unquote(&fold(text));
    NAMED
        .iter()
        .filter(|(_, names)| names.is_match(&folded))
        .map(|(owner, _)| *owner)
        .collect()
}
/// "This project", "bu projede": the project in front of the user.
static THIS_PROJECT: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:this (?:project|repo)|bu (?:proje|repo)\w*)"));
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

/// A preference stated outright: how to answer or write, a like, a name,
/// "from now on". "I want …" and "bana … yaz" alone are mostly a task.
static STATED: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:from now on|bundan sonra|tercih\w*|prefer\w*|i (?:like|love|hate|enjoy|dislike)|",
        r"remember that i|keep in mind|aklinda tut\w*|my favou?rite\w*|en sevdiğim\w*|my name|",
        r"benim ad\w*|always|her zaman)\b|\bbana\b.*\b(?:hitap|cevap)\w*|",
        r"\b(?:ingilizce|türkçe|in english|in turkish)\b.*\b(?:yaz\w*|kullan\w*|write|reply|cevap\w*)"
    ))
});

/// An app, a setting or another notes app as the target: "in Safari"
/// comes with a verb, "in this app", "Notes.app", "dark mode", "the blue
/// theme", "a new tab", "Notes'ta".
static APP_TARGET: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b[\w-]+\.app\b|\b(?:this|that|the|my) (?:app|application|uygulama\w*|editor|browser)\b|",
        r"\b(?:mode|modu\w*|theme|tema\w*|settings?|ayar\w*|new tabs?|sekme\w*)\b"
    ))
});
/// Another notes app named as the place: "Notes.app", "Apple Notes",
/// "Notes'ta", "the Notes app". Not the vault, even as "in Notes".
static NOTES_APP: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:notes\.app|apple notes|notes (?:app|uygulama\w*)|notes'\w+)\b"));
/// A verb that does work on the computer, in any clause.
static TASK_VERB: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:switch|open|run|use|launch|close|quit|turn (?:on|off)|enable|disable|install|click|",
        r"download|play|aç|açar mi\w*|açsana|çaliştir\w*|kullan\w*|başlat\w*|kapat\w*|tikla\w*|indir|yükle)\b"
    ))
});
/// "Türkçe kullan", "write in English": the language to answer in, a
/// preference, so its verb is not a task's.
static LANGUAGE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:ingilizce|türkçe|in english|in turkish)\b[^,;.]*?\b(?:yaz\w*|kullan\w*|write|reply|cevap\w*)",
    )
});

/// Whether the words hold a task for the computer: an app or a setting as
/// the target, a verb that does work, running, files, or opening an app.
/// Text dictated after a colon is a note's words, not the task.
fn holds_task(folded: &str) -> bool {
    // "Make a note to run …": the verb is the note's words.
    static NOTE_WORDS: LazyLock<Regex> = LazyLock::new(|| {
        re(r"\b(?:(?:make|take) a note (?:to|that)|note (?:to self|that)|not al\w*)\b")
    });
    // "Use bullet lists in your answers", "cevaplarda emoji kullanma": how
    // to answer, so its verb is not a task's.
    static ANSWERS: LazyLock<Regex> = LazyLock::new(|| {
        re(concat!(
            r"\b(?:in (?:your|the|all|my) (?:answers?|replies|responses?)|",
            r"when you (?:answer|reply|respond|write)|(?:cevap|yanit)lar(?:i[nm]?)?da|(?:cevap|yanit) verirken)\b"
        ))
    });
    static USE: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:use|kullan\w*)\b"));
    let head = folded.split(':').next().unwrap_or_default();
    // The note's words end at a second clause: "… and open Safari", "… ve
    // takvimi aç" is work again.
    static CLAUSE: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:and|then|ve|sonra)\b"));
    let head = match NOTE_WORDS.find(head) {
        Some(m) => {
            let rest = &head[m.end()..];
            let later = CLAUSE.find(rest).map_or("", |c| &rest[c.start()..]);
            format!("{} {later}", &head[..m.start()])
        }
        None => head.to_owned(),
    };
    let head = head.as_str();
    let head = LANGUAGE.replace_all(head, " ");
    let head = if ANSWERS.is_match(&head) {
        USE.replace_all(&head, " ").into_owned()
    } else {
        head.into_owned()
    };
    APP_TARGET.is_match(&head)
        || NOTES_APP.is_match(&head)
        || TASK_VERB.is_match(&head)
        || RUN.is_match(&head)
        || FILES.is_match(&head)
        || OPEN_APP.is_match(&head)
}

/// Whether a write the rules decided is clearly asked of memory, so the run
/// path carries it out: a preference stated outright, a new note asked for
/// by name ("make a note", "yeni bir not oluştur:"), or words that clearly
/// ask memory. Words that also hold a task ("always open links in a new tab
/// in Safari") are the task's. A local save keeps the old "remember …"
/// command, which already tells a fact from "remember how you did that" (a
/// workflow) and "remember when …" (talk).
pub fn clear_write(text: &str, route: &Route, rule: &str) -> bool {
    let folded = unquote(&fold(text));
    if route.owner == Owner::Local {
        return false;
    }
    let head = folded.split(':').next().unwrap_or_default();
    if route.owner == Owner::Notes && NOTES_APP.is_match(head) {
        // "Make a note in Notes.app": that app's work, not the vault's.
        return false;
    }
    if clear(text) {
        return true;
    }
    !holds_task(&folded)
        && (route.owner == Owner::Honcho && rule == "preference" && STATED.is_match(&folded)
            || route.owner == Owner::Notes
                && route.kind == Kind::Note
                && (NOTE_VERB.is_match(&folded) || NEW_NOTE.is_match(&folded)))
}

/// Story 6 typed: a project question that names none, with two or more
/// projects bound, is asked of memory, so the run path asks which project.
/// A task that shares a knowledge word ("show me the bundle size", "which
/// lesson is next in my course") is not a question about a project.
pub fn asks_which_project(text: &str, route: &Route, ctx: &Context) -> bool {
    /// A place of the user's own other than the project: "in my course".
    static OTHER_PLACE: LazyLock<Regex> =
        LazyLock::new(|| re(r"\b(?:in|on|from|for|of) (?:my|our|your) \w+"));
    let folded = unquote(&fold(text));
    route.need == Some(Need::Project)
        && ctx.projects.len() >= 2
        && QUESTION.is_match(&folded)
        && !holds_task(&folded)
        && !OTHER_PLACE.is_match(&folded)
}

/// "This project", "bu projede": the words name the project in front of the
/// user, so a rule for it is project knowledge, not a task.
pub fn this_project(text: &str) -> bool {
    THIS_PROJECT.is_match(&unquote(&fold(text)))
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

/// Whether the words name the project: its words, in order, among theirs
/// ("Proje A'da" names `Proje A`; "happen" does not name `app`).
pub fn names_project(said: &str, project: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        fold(text)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let (said, project) = (words(said), words(project));
    !project.is_empty() && said.windows(project.len()).any(|w| w == project.as_slice())
}

/// A save command: with no knowledge cue it wins over a project form.
static SAVE_COMMAND: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:save|remember|kaydet\w*|hatirla\w*|not al\w*)\b"));

/// What a project's knowledge records, asked of a project named next to it.
const RECORD_WORDS: &str = concat!(
    r"document(?:ed|ation)|conventions?|decisions?|decided|architecture|concepts?|",
    r"belge\w*|belgelen\w*|kural\w*|mimari\w*"
);
/// What a project's knowledge holds, named after the project's name.
const KNOWLEDGE_NOUNS: &str = concat!(
    r"glossary\w*|lesson\w*|bundle\w*|knowledge|okf|concepts?|deploy\w*|docs?|documentation|",
    r"decisions?|conventions?|architecture|rules?|karar\w*|kural\w*|mimari\w*|belge\w*"
);
/// The user as the subject: "did I", "my … plans".
static FIRST_PERSON: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:i|my|me|ben|benim)\b"));

/// Whether a project name is the assistant's own name. Bare or as an
/// address ("Sohi, …", "Sohi'den … istiyorum") it is the assistant; in a
/// project form ("Sohi projesinde", "Hover'ın glossary'sinde") it is the
/// project a bound folder holds.
pub fn is_brand(name: &str) -> bool {
    let name = fold(name.trim());
    ["sohi", "hover"].contains(&name.as_str()) || name == fold(crate::brand::brand!())
}

/// Whether the words name one of the projects in context, even bare. A
/// bare brand addresses the assistant, so it names no project.
fn names_a_project(folded: &str, ctx: &Context) -> bool {
    ctx.projects
        .iter()
        .any(|p| !is_brand(p) && names_project(folded, p))
}

/// A project's words as a pattern: whole words, any separator between.
fn name_pattern(project: &str) -> Option<String> {
    let words: Vec<String> = fold(project)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(regex::escape)
        .collect();
    (!words.is_empty()).then(|| words.join(r"[^\w]+"))
}

/// Whether the words name this project as a project, not as a word: next
/// to "project" or "proje" ("travel projesinde", "in the travel project"),
/// with `'s` before a knowledge noun ("örnek-app's deploy"), with a Turkish
/// suffix ("Proje A'da"; the brand only before a knowledge noun, so
/// "Sohi'den" stays an address), or a name that says project itself. "My
/// teacher's" is a person's, never the project's.
fn names_as_project(folded: &str, project: &str) -> bool {
    let Some(name) = name_pattern(project) else {
        return false;
    };
    if !names_project(folded, project) {
        return false;
    }
    if fold(project).contains("proje") {
        return true;
    }
    let nouns = KNOWLEDGE_NOUNS;
    let beside = format!(r"\b(?:project|proje)\w*\s+{name}\b|\b{name}\s+(?:project|proje)\w*");
    let owned = format!(r"\b{name}'s\s+(?:[\w-]+\s+)?(?:{nouns})\b");
    let mine = format!(r"\b(?:my|your|our|his|her|their)\s+{name}'s\b");
    let suffix = if is_brand(project) {
        format!(r"\b{name}'(?:[^s\W]\w*|s\w+)\s+(?:[\w-]+\s+)?(?:{nouns})\b")
    } else {
        format!(r"\b{name}'(?:[^s\W]\w*|s\w+)")
    };
    re(&beside).is_match(folded)
        || re(&owned).is_match(folded) && !re(&mine).is_match(folded)
        || re(&suffix).is_match(folded)
}

/// Whether the words name a project as a project, or ask what a project
/// records with the name next to the record word ("conventions documented
/// for travel", "travel's decisions"), the user not the subject.
fn names_a_project_as_one(folded: &str, ctx: &Context) -> bool {
    ctx.projects.iter().any(|p| names_as_project(folded, p))
        || !FIRST_PERSON.is_match(folded)
            && ctx.projects.iter().filter(|p| !is_brand(p)).any(|p| {
                name_pattern(p).is_some_and(|name| {
                    re(&format!(
                        r"\b(?:{RECORD_WORDS})\b(?:\s+[\w-]+){{0,2}}\s+(?:for|of|in|about|on)\s+(?:the\s+)?{name}\b|\b{name}(?:'\w+)?\s+(?:{RECORD_WORDS})\b"
                    ))
                    .is_match(folded)
                })
            })
}

/// The owner the words name, and the rule that saw it.
fn named_owner(folded: &str, ctx: &Context) -> Option<(Owner, &'static str)> {
    // A bare project name is a word ("when I travel"): it never outranks a
    // preference or Sohi's own history, unless what a project records is
    // asked of it ("What conventions are documented for örnek-app?").
    let preference = PREFERENCE.is_match(folded)
        || PERSONAL.is_match(folded)
        || LEANING.is_match(folded) && SELF.is_match(folded);
    // A project form alone loses to a save command or a preference: "my
    // teacher's …" said to remember is the user's fact.
    let project =
        names_a_project_as_one(folded, ctx) && !preference && !SAVE_COMMAND.is_match(folded);
    if HONCHO.is_match(folded) {
        Some((Owner::Honcho, "honcho"))
    } else if KNOWLEDGE.is_match(folded) || project {
        Some((Owner::Knowledge, "project knowledge"))
    } else if NOTES.is_match(folded) || FOLDER.is_match(folded) && folded.contains("vault") {
        Some((Owner::Notes, "notes"))
    } else if LOCAL.is_match(folded) {
        Some((Owner::Local, "own history"))
    } else if preference {
        Some((Owner::Honcho, "preference"))
    } else if NOTE_VERB.is_match(folded) {
        Some((Owner::Notes, "notes"))
    } else {
        None
    }
}

/// Write, read or neither, from the verbs and the question form. A stated
/// preference with no verb ("Bana kısa cevap ver.") is a write.
fn op(folded: &str, owner: Owner, rule: &str) -> Option<Op> {
    if PAST_SAVE.is_match(folded) {
        Some(Op::Read)
    } else if WRITE.is_match(folded)
        || NEW_NOTE.is_match(folded)
        || owner == Owner::Notes && FOLDER.is_match(folded)
    {
        Some(Op::Write)
    } else if owner == Owner::Honcho
        && rule == "preference"
        && INSTRUCTION.is_match(folded)
        && !QUESTION.is_match(folded)
    {
        // "Bundan sonra … list olarak ver": a standing preference, not a read.
        Some(Op::Write)
    } else if matches!(owner, Owner::Knowledge | Owner::Local) && FILES.is_match(folded) {
        None
    } else if READ.is_match(folded)
        || QUESTION.is_match(folded)
        || owner == Owner::Local && RUN.is_match(folded)
    {
        Some(Op::Read)
    } else if owner == Owner::Honcho && rule == "preference"
        || owner == Owner::Knowledge && INSTRUCTION.is_match(folded)
    {
        // A stated preference, or a rule for the project: both are writes.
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
        // A rule for the project, not a fact to record.
        Owner::Knowledge if INSTRUCTION.is_match(folded) && !WRITE.is_match(folded) => {
            Kind::Preference
        }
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

/// A new note's words: the request without its "make a note of" or "yeni
/// bir not oluştur:" lead-in, so the note is named by what it is about.
fn note_words(text: &str) -> String {
    static LEAD: LazyLock<Regex> = LazyLock::new(|| {
        re(concat!(
            r"(?i)^\s*(?:please |can you |could you )?(?:(?:make|take) a note(?: of| that| about)?|",
            r"note down|jot down)[,:]?\s+|^\s*(?:yeni (?:bir )?not|new note)\b[^:.!?\n]{0,24}:\s*"
        ))
    });
    let words = payload(&LEAD.replace(text, ""));
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => words,
    }
}

/// The local rules. Order: a negation or a task, a delete, an owner the
/// words name, then the old "remember …" and "recall …" commands, a memory
/// write with no owner, then a memory verb with no owner (unsure). Files
/// stop a delete or an ownerless request. Anything else is not memory.
pub fn rules(text: &str, ctx: &Context) -> Verdict {
    let folded = unquote(&fold(text));
    let task = REMIND_TO.is_match(&folded) && !PREFERENCE.is_match(&folded);
    if NEGATION.is_match(&folded)
        || task
        || OPEN_APP.is_match(&folded)
        || BARE_FORGET.is_match(folded.trim_start())
    {
        return Verdict::NotMemory;
    }
    // Files, folders and repos are the file tools' work unless a memory
    // source is named as where they are.
    let files = FILES.is_match(&folded) && !MEMORY_PLACE.is_match(&folded);
    let deleting =
        FORGET.is_match(&folded) || REMOVE.is_match(&folded) && MEMORY_THING.is_match(&folded);
    if deleting && files {
        return Verdict::NotMemory;
    }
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
        if let Some(op) = op(&rest, owner, rule) {
            let mut route = Route::new(owner, op, text);
            // A project question that names none, with no single project in
            // context, asks which one first.
            let project_known = names_a_project(&rest, ctx)
                || names_a_project_as_one(&rest, ctx)
                || THIS_PROJECT.is_match(&rest)
                || ctx.projects.len() == 1;
            if owner == Owner::Knowledge && op == Op::Read && !project_known {
                route.need = Some(Need::Project);
            }
            if op == Op::Read {
                if save_after.is_some() && owner != Owner::Honcho {
                    route.then_save = Some(Owner::Honcho);
                    // Search for what was asked, not for the save phrase.
                    route.payload = payload(&SAVE_PHRASE.replace(text, ""));
                }
                if owner == Owner::Honcho && rule == "preference" && CONTENT.is_match(&rest) {
                    route.also_read = Some(Owner::Notes);
                }
            }
            return Verdict::Memory(route, rule);
        }
        // A memory source named with a verb the rules do not know: a model
        // may know. Files and running things stay the tools' work.
        let named = NAMED_SOURCE.is_match(&rest);
        return if named && !FILES.is_match(&rest) && !RUN.is_match(&rest) {
            Verdict::Unsure
        } else {
            Verdict::NotMemory
        };
    }
    match command(text) {
        Some((true, _)) => {
            return Verdict::Memory(Route::new(Owner::Local, Op::Write, text), "save command")
        }
        Some((false, _)) => return Verdict::Memory(Route::everywhere(text), "recall command"),
        None => {}
    }
    if files {
        return Verdict::NotMemory;
    }
    if KEEP_VERB.is_match(&folded) && !QUESTION.is_match(&folded) {
        return Verdict::Memory(Route::new(Owner::Local, Op::Write, text), "save");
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
