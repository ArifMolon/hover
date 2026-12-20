//! Prints how the memory router's rules and the run-path preview read each
//! sentence. No model, store or network is used. The rules run with no
//! entry-point hint, as on the typed run path; a voice tool passes one.
//!
//! cargo run -q --example route_probe -- [--projects "sohi,travel"] "Sentence." ...
use reflexdesk::{
    engine::preview::{self, preview},
    memory::route::{rules, Context, Verdict},
};

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let mut projects = Vec::new();
    if args.peek().map(String::as_str) == Some("--projects") {
        args.next();
        let names = args.next().unwrap_or_default();
        projects = names.split(',').map(|p| p.trim().to_owned()).collect();
    }
    let ctx = Context {
        projects: &projects,
        ..Default::default()
    };
    for said in args {
        let rule = match rules(&said, &ctx) {
            Verdict::Memory(r, name) => {
                format!("{:?} {:?} need={:?} (rule {name})", r.owner, r.op, r.need)
            }
            Verdict::NotMemory => "not memory".into(),
            Verdict::Unsure => "unsure".into(),
        };
        let route = preview(&said, preview::Context::default()).route;
        println!("{said}\n  rules: {rule}\n  preview: {route}");
    }
}
