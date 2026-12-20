//! The product name this build shows. build.rs takes it from the pack through
//! `HOVER_BRAND`; a build without one is Hover. Identifiers do not change.

/// The name as a literal, for `concat!`.
macro_rules! brand {
    () => {
        env!("BRAND")
    };
}
pub(crate) use brand;

pub const NAME: &str = brand!();

/// A tenant pack's id and admin address, fixed at build time. A plain pack has neither.
pub const TENANT: Option<&str> = some(env!("TENANT"));
pub const ADMIN: Option<&str> = some(env!("ADMIN"));
const fn some(value: &'static str) -> Option<&'static str> {
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// A regex group for what a user may call the product: `brand`, or Hover, in
/// any case. Every matcher on user input takes the name from here.
pub(crate) fn heard(brand: &str) -> String {
    if brand.eq_ignore_ascii_case("hover") {
        "(?i:hover)".into()
    } else {
        format!("(?i:hover|{})", regex::escape(brand))
    }
}

#[cfg(test)]
mod tests {
    use super::{heard, NAME};
    use regex::Regex;

    /// The source without its tests and comment lines, with each
    /// `concat!(.., brand!(), ..)` written as one literal holding `{B}`.
    fn shown(source: &str) -> String {
        let code = source.split("#[cfg(test)]\nmod ").next().unwrap();
        let code: Vec<&str> = code
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect();
        let mut code = code.join("\n");
        for (pattern, with) in [
            (r#""\s*,\s*brand!\(\)\s*,\s*""#, "{B}"),
            (r#"\bbrand!\(\)\s*,\s*""#, r#""{B}"#),
            (r#""\s*,\s*brand!\(\)(\s*,?\s*\))"#, r#"{B}"$1"#),
        ] {
            code = Regex::new(pattern)
                .unwrap()
                .replace_all(&code, with)
                .into_owned();
        }
        code
    }

    macro_rules! sources {
        ($($path:literal),*) => { [$(($path, include_str!($path))),*] };
    }

    /// What the default pack showed before the name came from the pack. A
    /// literal with `{B}` in Hover's place builds back to these exact bytes.
    #[test]
    fn every_shown_sentence_takes_the_brand() {
        let sources = sources![
            "tools.rs",
            "engine.rs",
            "engine/launch.rs",
            "engine/displays.rs",
            "engine/post_tabs.rs",
            "model.rs",
            "platform/macos.rs",
            "platform/mod.rs",
            "mcp.rs",
            "accounts.rs",
            "main.rs",
            "doctor.rs",
            "voice.rs",
            "fish.rs"
        ];
        let sentences: &[(&str, &[&str])] = &[
            ("tools.rs", &[
                "Carry out a desktop action or follow-up. Preserve the goal, constraints, display wording and references to earlier actions. Your screen is the display with the Hover widget. Hover handles changes to its own speaking voice outside this tool.",
                "Save a new personal fact the speaker provides. Requests to remember how Hover did a task or to save a workflow go to run_desktop_task.",
                "for Hover panels",
                "for panels inside Hover",
            ]),
            ("engine.rs", &[
                "Direct · Hover",
                "Which items should I close? If you mean the tabs Hover opened, say “close the tabs you just opened.”",
                "Complete a verified task in this conversation, then ask Hover to remember how it did it.",
                "Apply the requested action in Hover",
            ]),
            ("engine/launch.rs", &["Allow Accessibility for Hover to place the window"]),
            ("engine/displays.rs", &[
                "Show Hover’s widget to choose its display",
                "The display Hover was using has disconnected",
                "main display and Hover’s screen",
                "Hover’s screen",
            ]),
            ("engine/post_tabs.rs", &[
                "Hover couldn’t verify the browser tab identities",
                "Allow Accessibility for Hover to read the browser's links.",
                "Bring the source page to the front in your browser so Hover can read its links.",
                "Hover couldn’t read the active web page’s address. Wait for it to load and try again.",
                "Hover couldn’t verify the current browser’s tab strip.",
            ]),
            ("model.rs", &[
                "The input monitor that pauses Hover when you move the mouse or type is not running. Restart Hover.",
                "Open Desktop setup to allow Accessibility for this copy of Hover.",
                "Open Desktop setup to allow Input Monitoring for this copy of Hover.",
                "Desktop control is reconnecting. Restart Hover if the input monitor stays offline.",
            ]),
            ("platform/macos.rs", &[
                "Allow Accessibility for Hover to read controls. You can still open apps and search the web.",
                "Bring the browser window where Hover opened those tabs to the front.",
            ]),
            ("platform/mod.rs", &[
                "Bring the browser window where Hover opened those tabs to the front.",
                "Hover couldn’t verify the browser tab identities",
            ]),
        ];
        let left = Regex::new(r#""(?:[^"\\\n]|\\.)*Hover(?:[^"\\\n]|\\.)*""#).unwrap();
        for (path, source) in sources {
            let code = shown(source);
            for (_, wanted) in sentences.iter().filter(|(file, _)| *file == path) {
                for sentence in *wanted {
                    let literal = format!("\"{}\"", sentence.replace("Hover", "{B}"));
                    assert!(code.contains(&literal), "{path}: {sentence}");
                }
            }
            // The default pack's spoken "in Hover" stays accepted.
            let code = code.replace("| in Hover|", "|");
            assert_eq!(left.find(&code).map(|m| m.as_str()), None, "{path}");
        }
        assert!(include_str!("../native/desktop.m").contains(r#"@BRAND " last looked here""#));
    }

    /// The same text through the running code, in the build's own name.
    #[test]
    fn the_brand_reaches_what_callers_read() {
        use crate::{model::Permissions, tools};
        let named = |text: &str| text.replace("Hover", NAME);
        let native = tools::listed(tools::CATALOGUE, tools::Reach::Native, false);
        assert!(native.contains(&named("control_app_ui for Hover panels")));
        assert!(tools::realtime_listed(tools::CATALOGUE)
            .contains(&named("control_app_ui for panels inside Hover")));
        assert_eq!(
            Permissions::default().control_issue_on(&crate::platform::Capabilities {
                desktop_control: true,
                platform: "macos",
                ..crate::platform::capabilities()
            }),
            named("Open Desktop setup to allow Accessibility for this copy of Hover.")
        );
    }

    /// The voice recognises a permission failure by its opening words, so
    /// each sender's own sentence has to keep matching.
    #[test]
    fn every_accessibility_sender_is_recognised_by_the_voice() {
        let opening = Regex::new(r#""(Allow Accessibility for \{B\} [^"]*)""#).unwrap();
        let mut senders = 0;
        for (path, source) in sources![
            "engine/launch.rs",
            "engine/post_tabs.rs",
            "platform/macos.rs"
        ] {
            for sent in opening.captures_iter(&shown(source)) {
                let error = anyhow::anyhow!(sent[1].replace("{B}", NAME));
                let heard = crate::voice::access_error("inspect_screen", &error);
                assert_eq!(heard.map(|h| h.0), Some("accessibility"), "{path}");
                senders += 1;
            }
        }
        assert_eq!(senders, 3);
    }

    #[test]
    fn a_user_may_call_the_product_by_its_brand_or_hover() {
        let heard_in = |brand: &str| Regex::new(&format!("^{}$", heard(brand))).unwrap();
        for said in ["hover", "Hover", "sohi", "SOHI"] {
            assert!(heard_in("Sohi").is_match(said), "{said}");
        }
        assert!(!heard_in("Hover").is_match("sohi"));
        let odd = heard_in("S.o+hi");
        assert!(odd.is_match("s.o+hi") && odd.is_match("hover"));
        assert!(!odd.is_match("Sxoohi"));
    }
}
