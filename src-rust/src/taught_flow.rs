//! Domain model, recording session state machine, privacy checks, and flat
//! contract validation for taught flows (user-demonstrated procedures split
//! into reusable single-app activities).
//!
//! Existing `workflow::Workflow` and the `workflows` table stay untouched.
use crate::guard::Redactor;
use anyhow::{bail, ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub const MAX_SESSION_EVENTS: usize = 2_000;
pub const MAX_SESSION_TRANSCRIPTS: usize = 500;
pub const MAX_TEXT_CHARS: usize = 1_200;
pub const MAX_ACTIVITIES_PER_FLOW: usize = 32;
pub const MAX_STEPS_PER_ACTIVITY: usize = 64;
pub const MAX_FLOW_JSON_BYTES: usize = 128_000;

/// Cut a string safely on a char boundary.
pub(crate) fn clip_chars(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for ch in text.chars().take(max_chars) {
        out.push(ch);
    }
    out
}

/// Lifecycle of a live demonstration session (`idle -> recording <-> paused -> stopped`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingState {
    #[default]
    Idle,
    Recording,
    Paused,
    Stopped,
}

/// Accessibility locator for a recorded UI control. Coordinates are only a
/// last-resort tie-breaker hint; mechanical replay never clicks them alone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StepTarget {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub identifier: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub window_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint_xy: Option<(f64, f64)>,
}

impl StepTarget {
    /// True when the locator has an accessibility identity strong enough for
    /// deterministic mechanical lookup (never relying on coordinates alone).
    pub fn has_ax_identity(&self) -> bool {
        !self.role.trim().is_empty()
            && (!self.title.trim().is_empty() || !self.identifier.trim().is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RawEventKind {
    Click,
    TextCommit,
    Shortcut,
    AppSwitch,
    WindowChange,
}

/// Single sanitized event captured during a recording session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RawEvent {
    pub at_ms: u64,
    pub kind: RawEventKind,
    #[serde(default)]
    pub app_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub bundle_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub window_title: String,
    #[serde(default)]
    pub target: StepTarget,
    /// Committed field value (`AXValue`), never raw keystrokes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Key chord such as `Cmd+Shift+P`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    #[serde(default)]
    pub redacted: bool,
}

/// Unsanitized event emitted by the OS listener before privacy checks run.
#[derive(Clone, Debug)]
pub struct CapturedEvent {
    pub at_ms: u64,
    pub kind: RawEventKind,
    pub app_name: String,
    pub bundle_id: String,
    pub window_title: String,
    pub target: StepTarget,
    pub value: Option<String>,
    pub shortcut: Option<String>,
    pub is_password: bool,
    pub is_private_window: bool,
}

/// Optional timestamped STT line spoken while demonstrating. Raw audio is never persisted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// Stored recording session with pause-aware elapsed time and privacy counters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecordingSession {
    pub id: String,
    pub state: RecordingState,
    pub created_at: String,
    pub updated_at: String,
    pub mic_enabled: bool,
    pub elapsed_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_since_ms: Option<u64>,
    #[serde(default)]
    pub events: Vec<RawEvent>,
    #[serde(default)]
    pub transcripts: Vec<TranscriptSegment>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary_note: String,
    #[serde(default)]
    pub dropped_private_count: u64,
    #[serde(default)]
    pub redacted_count: u64,
}

impl RecordingSession {
    pub fn new(id: impl Into<String>, now_rfc3339: impl Into<String>, mic_enabled: bool) -> Self {
        let now = now_rfc3339.into();
        Self {
            id: id.into(),
            state: RecordingState::Idle,
            created_at: now.clone(),
            updated_at: now,
            mic_enabled,
            elapsed_ms: 0,
            active_since_ms: None,
            events: Vec::new(),
            transcripts: Vec::new(),
            summary_note: String::new(),
            dropped_private_count: 0,
            redacted_count: 0,
        }
    }

    pub fn start(&mut self, now_ms: u64, now_rfc3339: impl Into<String>) -> Result<()> {
        ensure!(
            self.state == RecordingState::Idle,
            "Recording session can only start from idle"
        );
        self.state = RecordingState::Recording;
        self.active_since_ms = Some(now_ms);
        self.updated_at = now_rfc3339.into();
        Ok(())
    }

    pub fn pause(&mut self, now_ms: u64, now_rfc3339: impl Into<String>) -> Result<()> {
        ensure!(
            self.state == RecordingState::Recording,
            "Recording session is not actively recording"
        );
        self.accumulate(now_ms);
        self.state = RecordingState::Paused;
        self.updated_at = now_rfc3339.into();
        Ok(())
    }

    pub fn resume(&mut self, now_ms: u64, now_rfc3339: impl Into<String>) -> Result<()> {
        ensure!(
            self.state == RecordingState::Paused,
            "Recording session is not paused"
        );
        self.state = RecordingState::Recording;
        self.active_since_ms = Some(now_ms);
        self.updated_at = now_rfc3339.into();
        Ok(())
    }

    pub fn stop(&mut self, now_ms: u64, now_rfc3339: impl Into<String>) -> Result<()> {
        ensure!(
            matches!(
                self.state,
                RecordingState::Recording | RecordingState::Paused
            ),
            "Recording session is not running"
        );
        if self.state == RecordingState::Recording {
            self.accumulate(now_ms);
        }
        self.state = RecordingState::Stopped;
        self.active_since_ms = None;
        self.updated_at = now_rfc3339.into();
        Ok(())
    }

    pub fn current_elapsed_ms(&self, now_ms: u64) -> u64 {
        match (self.state, self.active_since_ms) {
            (RecordingState::Recording, Some(since)) => {
                self.elapsed_ms.saturating_add(now_ms.saturating_sub(since))
            }
            _ => self.elapsed_ms,
        }
    }

    pub fn set_mic_enabled(&mut self, enabled: bool, now_rfc3339: impl Into<String>) {
        self.mic_enabled = enabled;
        self.updated_at = now_rfc3339.into();
    }

    /// Record one OS event after enforcing password/private-window drops and
    /// checking full text with `Redactor::secret` **before** truncating.
    /// Returns `Ok(true)` if stored, `Ok(false)` if ignored (paused or private).
    pub fn push_event(&mut self, captured: CapturedEvent, redactor: &Redactor) -> Result<bool> {
        if self.state != RecordingState::Recording {
            return Ok(false);
        }
        if captured.is_password || captured.is_private_window {
            self.dropped_private_count = self.dropped_private_count.saturating_add(1);
            return Ok(false);
        }
        ensure!(
            self.events.len() < MAX_SESSION_EVENTS,
            "Recording reached the event limit ({MAX_SESSION_EVENTS})"
        );

        let mut redacted = false;
        let window_title = if redactor.secret(&captured.window_title) {
            redacted = true;
            String::new()
        } else {
            clip_chars(&captured.window_title, 200)
        };
        let target_title = if redactor.secret(&captured.target.title) {
            redacted = true;
            String::new()
        } else {
            clip_chars(&captured.target.title, 200)
        };
        let value = match captured.value {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    None
                } else if redactor.secret(trimmed) {
                    redacted = true;
                    None
                } else {
                    Some(clip_chars(trimmed, MAX_TEXT_CHARS))
                }
            }
            None => None,
        };
        if redacted {
            self.redacted_count = self.redacted_count.saturating_add(1);
        }

        let target = StepTarget {
            role: clip_chars(&captured.target.role, 80),
            title: target_title,
            identifier: clip_chars(&captured.target.identifier, 120),
            window_title: window_title.clone(),
            hint_xy: captured.target.hint_xy,
        };
        self.events.push(RawEvent {
            at_ms: captured.at_ms,
            kind: captured.kind,
            app_name: clip_chars(&captured.app_name, 120),
            bundle_id: clip_chars(&captured.bundle_id, 160),
            window_title,
            target,
            value,
            shortcut: captured.shortcut.map(|s| clip_chars(&s, 60)),
            redacted,
        });
        Ok(true)
    }

    /// Record a timestamped transcript line (checked for secrets before truncation).
    pub fn push_transcript(
        &mut self,
        start_ms: u64,
        end_ms: u64,
        text: &str,
        redactor: &Redactor,
    ) -> Result<bool> {
        if self.state != RecordingState::Recording || !self.mic_enabled {
            return Ok(false);
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }
        if redactor.secret(trimmed) {
            self.redacted_count = self.redacted_count.saturating_add(1);
            return Ok(false);
        }
        ensure!(
            self.transcripts.len() < MAX_SESSION_TRANSCRIPTS,
            "Recording reached the transcript limit ({MAX_SESSION_TRANSCRIPTS})"
        );
        self.transcripts.push(TranscriptSegment {
            start_ms,
            end_ms: end_ms.max(start_ms),
            text: clip_chars(trimmed, MAX_TEXT_CHARS),
        });
        Ok(true)
    }

    /// Optional short written note entered after stopping (especially when mic was off).
    pub fn set_summary_note(&mut self, note: &str, redactor: &Redactor) -> Result<()> {
        let trimmed = note.trim();
        if trimmed.is_empty() {
            self.summary_note.clear();
            return Ok(());
        }
        if redactor.secret(trimmed) {
            self.redacted_count = self.redacted_count.saturating_add(1);
            bail!("Summary note contains a secret and was not stored");
        }
        self.summary_note = clip_chars(trimmed, MAX_TEXT_CHARS);
        Ok(())
    }

    fn accumulate(&mut self, now_ms: u64) {
        if let Some(since) = self.active_since_ms.take() {
            self.elapsed_ms = self.elapsed_ms.saturating_add(now_ms.saturating_sub(since));
        }
    }
}

/// Event paired with any overlapping narration lines for the activity segmenter.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AnnotatedEvent<'a> {
    pub index: usize,
    pub event: &'a RawEvent,
    pub narration: Vec<&'a str>,
}

/// Align transcript segments with events by timestamp (with a small grace window
/// so spoken explanations right before or after a click attach cleanly).
pub fn join_events_and_transcript<'a>(
    events: &'a [RawEvent],
    transcripts: &'a [TranscriptSegment],
    grace_ms: u64,
) -> Vec<AnnotatedEvent<'a>> {
    events
        .iter()
        .enumerate()
        .map(|(index, event)| {
            let narration = transcripts
                .iter()
                .filter(|seg| {
                    event.at_ms >= seg.start_ms.saturating_sub(grace_ms)
                        && event.at_ms <= seg.end_ms.saturating_add(grace_ms)
                })
                .map(|seg| seg.text.as_str())
                .collect();
            AnnotatedEvent {
                index,
                event,
                narration,
            }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    Mechanical,
    Decision,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityStatus {
    #[default]
    Active,
    Stale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    String,
    Integer,
    Number,
    Boolean,
}

/// Flat schema field matching the discipline enforced in `sources.rs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldSpec {
    pub name: String,
    pub kind: FieldType,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum StepAction {
    Click,
    TypeText {
        /// Literal text or `{{input_name}}` placeholder resolved from activity inputs.
        value: String,
    },
    Shortcut {
        keys: String,
    },
    FocusApp {
        app_name: String,
    },
}

/// One concrete UI step inside a mechanical activity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecordedStep {
    pub target: StepTarget,
    pub action: StepAction,
    #[serde(default)]
    pub irreversible: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// Optional mapping from an activity to a runtime tool source (e.g. Orca CLI or MCP).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolBinding {
    pub tool_name: String,
    /// Maps tool argument name -> literal JSON string or `{{input_name}}` template.
    #[serde(default)]
    pub arg_map: BTreeMap<String, String>,
    #[serde(default)]
    pub irreversible: bool,
}

/// Reusable single-app DDD unit belonging to one or more taught flows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub id: String,
    pub name: String,
    pub app: String,
    pub purpose: String,
    pub kind: ActivityKind,
    #[serde(default)]
    pub status: ActivityStatus,
    #[serde(default)]
    pub inputs: Vec<FieldSpec>,
    #[serde(default)]
    pub outputs: Vec<FieldSpec>,
    #[serde(default)]
    pub steps: Vec<RecordedStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_binding: Option<ToolBinding>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub example_note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_reason: Option<String>,
    #[serde(default = "default_version")]
    pub version: u32,
}

fn default_version() -> u32 {
    1
}

/// Source expression for wiring one activity's input inside a taught flow.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum InputSource {
    /// Pull value from the flow's top-level input map.
    FlowInput { name: String },
    /// Pull value from a prior activity's output map.
    ActivityOutput { activity_id: String, name: String },
    /// Fixed literal string value.
    Literal { value: Value },
}

/// Input wiring for a single activity invocation inside a taught flow.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityInvocation {
    pub activity_id: String,
    #[serde(default)]
    pub args: BTreeMap<String, InputSource>,
}

/// Saved user-demonstrated process composed of reusable activities.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaughtFlow {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub inputs: Vec<FieldSpec>,
    #[serde(default)]
    pub steps: Vec<ActivityInvocation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_session_id: Option<String>,
    #[serde(default = "default_version")]
    pub version: u32,
    pub updated_at: String,
}

/// Validate a flat JSON object against declared `FieldSpec` entries.
pub fn validate_flat_args(schema: &[FieldSpec], values: &Map<String, Value>) -> Result<()> {
    for field in schema {
        match values.get(&field.name) {
            None | Some(Value::Null) if field.required => {
                bail!("Missing required field '{}'", field.name);
            }
            None | Some(Value::Null) => continue,
            Some(val) => {
                let ok = match field.kind {
                    FieldType::String => val.is_string(),
                    FieldType::Integer => val.as_i64().is_some(),
                    FieldType::Number => val.is_number(),
                    FieldType::Boolean => val.is_boolean(),
                };
                ensure!(
                    ok,
                    "Field '{}' has invalid type (expected {:?})",
                    field.name,
                    field.kind
                );
            }
        }
    }
    for key in values.keys() {
        ensure!(
            schema.iter().any(|f| &f.name == key),
            "Unexpected field '{key}'"
        );
    }
    Ok(())
}

/// Resolve an activity invocation's argument bindings using flow inputs and prior outputs.
pub fn resolve_invocation_args(
    invocation: &ActivityInvocation,
    flow_inputs: &Map<String, Value>,
    prior_outputs: &BTreeMap<String, Map<String, Value>>,
) -> Result<Map<String, Value>> {
    let mut out = Map::new();
    for (arg_name, src) in &invocation.args {
        let value = match src {
            InputSource::FlowInput { name } => flow_inputs
                .get(name)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Flow input '{name}' not provided"))?,
            InputSource::ActivityOutput { activity_id, name } => prior_outputs
                .get(activity_id)
                .and_then(|m| m.get(name))
                .cloned()
                .ok_or_else(|| {
                    anyhow::anyhow!("Output '{name}' from activity '{activity_id}' not available")
                })?,
            InputSource::Literal { value } => value.clone(),
        };
        out.insert(arg_name.clone(), value);
    }
    Ok(out)
}

/// The names of the `{{name}}` placeholders in a template, in order.
pub fn placeholders(template: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        let Some(close) = after.find("}}") else { break };
        out.push(&after[..close]);
        rest = &after[close + 2..];
    }
    out
}

/// Substitute `{{name}}` placeholders in a string template from flat argument
/// values. One pass: a value that itself holds `{{other}}` is never expanded.
pub fn render_template(template: &str, args: &Map<String, Value>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        match after.find("}}") {
            Some(close) => {
                match args.get(&after[..close]) {
                    Some(Value::String(s)) => out.push_str(s),
                    Some(other) => out.push_str(&other.to_string()),
                    None => out.push_str(&rest[open..open + 2 + close + 2]),
                }
                rest = &after[close + 2..];
            }
            None => {
                out.push_str(&rest[open..]);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn validate_activity(activity: &Activity) -> Result<()> {
    ensure!(!activity.id.trim().is_empty(), "Activity id is required");
    ensure!(
        !activity.name.trim().is_empty() && activity.name.chars().count() <= 120,
        "Activity name must be 1..=120 chars"
    );
    ensure!(!activity.app.trim().is_empty(), "Activity app is required");
    ensure!(
        activity.steps.len() <= MAX_STEPS_PER_ACTIVITY,
        "Activity exceeds max steps ({MAX_STEPS_PER_ACTIVITY})"
    );
    if activity.kind == ActivityKind::Mechanical && activity.tool_binding.is_none() {
        ensure!(
            !activity.steps.is_empty(),
            "Mechanical activity '{}' needs steps or a tool binding",
            activity.name
        );
        for (idx, step) in activity.steps.iter().enumerate() {
            if !matches!(
                step.action,
                StepAction::FocusApp { .. } | StepAction::Shortcut { .. }
            ) {
                ensure!(
                    step.target.has_ax_identity(),
                    "Mechanical step {} in '{}' lacks AX role/title/identifier identity",
                    idx + 1,
                    activity.name
                );
            }
        }
    }
    Ok(())
}

pub fn validate_taught_flow(flow: &TaughtFlow) -> Result<()> {
    ensure!(!flow.id.trim().is_empty(), "Taught flow id is required");
    ensure!(
        !flow.name.trim().is_empty() && flow.name.chars().count() <= 120,
        "Taught flow name must be 1..=120 chars"
    );
    ensure!(
        !flow.steps.is_empty() && flow.steps.len() <= MAX_ACTIVITIES_PER_FLOW,
        "Taught flow must have 1..={MAX_ACTIVITIES_PER_FLOW} activities"
    );
    let encoded = serde_json::to_vec(flow)?;
    ensure!(
        encoded.len() <= MAX_FLOW_JSON_BYTES,
        "Taught flow exceeds {MAX_FLOW_JSON_BYTES} bytes"
    );
    Ok(())
}

/// Check at save time that a flow's wiring holds, so a bad edit or a model
/// error fails on the review card and not halfway through a run. `activities`
/// must hold every activity the flow's steps use.
pub fn validate_wiring(flow: &TaughtFlow, activities: &[Activity]) -> Result<()> {
    validate_taught_flow(flow)?;
    for activity in activities {
        validate_activity(activity)?;
        let declared = |name: &str| activity.inputs.iter().any(|f| f.name == name);
        let mut templates: Vec<&str> = Vec::new();
        for step in &activity.steps {
            if let StepAction::TypeText { value } = &step.action {
                templates.push(value);
            }
        }
        if let Some(binding) = &activity.tool_binding {
            templates.extend(binding.arg_map.values().map(String::as_str));
        }
        for name in templates.into_iter().flat_map(placeholders) {
            ensure!(
                declared(name),
                "Activity '{}' uses {{{{{name}}}}} but does not declare it as an input",
                activity.name
            );
        }
    }
    let find = |id: &str| activities.iter().find(|a| a.id == id);
    for (idx, invocation) in flow.steps.iter().enumerate() {
        let activity = find(&invocation.activity_id).ok_or_else(|| {
            anyhow::anyhow!(
                "Step {} uses missing activity '{}'",
                idx + 1,
                invocation.activity_id
            )
        })?;
        for (arg, source) in &invocation.args {
            ensure!(
                activity.inputs.iter().any(|f| &f.name == arg),
                "Step {} passes '{arg}', which '{}' does not declare",
                idx + 1,
                activity.name
            );
            match source {
                InputSource::FlowInput { name } => ensure!(
                    flow.inputs.iter().any(|f| &f.name == name),
                    "Step {} reads flow input '{name}', which the flow does not declare",
                    idx + 1
                ),
                InputSource::ActivityOutput { activity_id, name } => {
                    let earlier = flow.steps[..idx]
                        .iter()
                        .any(|s| &s.activity_id == activity_id);
                    ensure!(
                        earlier,
                        "Step {} reads an output of '{activity_id}', which does not run earlier",
                        idx + 1
                    );
                    ensure!(
                        find(activity_id)
                            .is_some_and(|a| a.outputs.iter().any(|f| &f.name == name)),
                        "Step {} reads output '{name}', which '{activity_id}' does not declare",
                        idx + 1
                    );
                }
                InputSource::Literal { .. } => {}
            }
        }
        for field in activity.inputs.iter().filter(|f| f.required) {
            ensure!(
                invocation.args.contains_key(&field.name),
                "Step {} does not give '{}' the required input '{}'",
                idx + 1,
                activity.name,
                field.name
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_redactor(secret: &str) -> Redactor {
        Redactor::new(vec![secret.to_owned()])
    }

    #[test]
    fn session_tracks_pause_resume_and_drops_private_or_secret_data() {
        let redactor = test_redactor("sk-super-secret-value-123456");
        let mut s = RecordingSession::new("rec-1", "2026-12-20T03:00:00Z", true);
        assert_eq!(s.state, RecordingState::Idle);
        assert!(s.pause(100, "2026-12-20T03:00:01Z").is_err());

        s.start(1_000, "2026-12-20T03:00:01Z").unwrap();
        // Private window event dropped completely
        let stored_priv = s
            .push_event(
                CapturedEvent {
                    at_ms: 1_500,
                    kind: RawEventKind::Click,
                    app_name: "Chrome".into(),
                    bundle_id: "com.google.Chrome".into(),
                    window_title: "Incognito".into(),
                    target: StepTarget {
                        role: "AXButton".into(),
                        title: "Pay".into(),
                        ..Default::default()
                    },
                    value: Some("hello".into()),
                    shortcut: None,
                    is_password: false,
                    is_private_window: true,
                },
                &redactor,
            )
            .unwrap();
        assert!(!stored_priv);
        assert_eq!(s.dropped_private_count, 1);

        // Secret spanning beyond MAX_TEXT_CHARS must still be caught before cutting.
        let long_secret = format!(
            "{}sk-super-secret-value-123456",
            "a".repeat(MAX_TEXT_CHARS + 50)
        );
        let stored_sec = s
            .push_event(
                CapturedEvent {
                    at_ms: 2_000,
                    kind: RawEventKind::TextCommit,
                    app_name: "Notes".into(),
                    bundle_id: "com.apple.Notes".into(),
                    window_title: "Draft".into(),
                    target: StepTarget {
                        role: "AXTextArea".into(),
                        title: "Body".into(),
                        ..Default::default()
                    },
                    value: Some(long_secret),
                    shortcut: None,
                    is_password: false,
                    is_private_window: false,
                },
                &redactor,
            )
            .unwrap();
        assert!(stored_sec);
        assert!(s.events[0].value.is_none());
        assert!(s.events[0].redacted);
        assert_eq!(s.redacted_count, 1);

        // Pause excludes idle duration; resume continues counting.
        s.pause(3_000, "2026-12-20T03:00:03Z").unwrap();
        assert_eq!(s.current_elapsed_ms(10_000), 2_000);
        s.resume(10_000, "2026-12-20T03:00:10Z").unwrap();
        s.stop(12_500, "2026-12-20T03:00:12Z").unwrap();
        assert_eq!(s.state, RecordingState::Stopped);
        assert_eq!(s.elapsed_ms, 4_500);
    }

    #[test]
    fn joins_transcript_with_grace_window() {
        let redactor = Redactor::default();
        let mut s = RecordingSession::new("rec-2", "2026-12-20T03:00:00Z", true);
        s.start(0, "2026-12-20T03:00:00Z").unwrap();
        s.push_event(
            CapturedEvent {
                at_ms: 5_000,
                kind: RawEventKind::Click,
                app_name: "Mail".into(),
                bundle_id: "com.apple.mail".into(),
                window_title: "Inbox".into(),
                target: StepTarget {
                    role: "AXButton".into(),
                    title: "Filter".into(),
                    ..Default::default()
                },
                value: None,
                shortcut: None,
                is_password: false,
                is_private_window: false,
            },
            &redactor,
        )
        .unwrap();
        s.push_transcript(3_500, 4_800, "Click filter for VIP senders", &redactor)
            .unwrap();
        s.push_transcript(20_000, 22_000, "Unrelated later remark", &redactor)
            .unwrap();
        let joined = join_events_and_transcript(&s.events, &s.transcripts, 500);
        assert_eq!(joined[0].narration, vec!["Click filter for VIP senders"]);
    }

    #[test]
    fn validates_flat_schema_and_resolves_activity_bindings() {
        let schema = vec![
            FieldSpec {
                name: "project".into(),
                kind: FieldType::String,
                required: true,
                description: "Target repo".into(),
            },
            FieldSpec {
                name: "limit".into(),
                kind: FieldType::Integer,
                required: false,
                description: "Max items".into(),
            },
        ];
        let good = json!({"project": "hover", "limit": 5})
            .as_object()
            .unwrap()
            .clone();
        assert!(validate_flat_args(&schema, &good).is_ok());

        let bad_type = json!({"project": "hover", "limit": "5"})
            .as_object()
            .unwrap()
            .clone();
        assert!(validate_flat_args(&schema, &bad_type).is_err());

        let extra = json!({"project": "hover", "nope": true})
            .as_object()
            .unwrap()
            .clone();
        assert!(validate_flat_args(&schema, &extra).is_err());

        let mut prior = BTreeMap::new();
        prior.insert(
            "read-mail".to_owned(),
            json!({"subject": "Fix login"}).as_object().unwrap().clone(),
        );
        let inv = ActivityInvocation {
            activity_id: "launch-agent".into(),
            args: BTreeMap::from([
                (
                    "project".into(),
                    InputSource::FlowInput {
                        name: "project".into(),
                    },
                ),
                (
                    "prompt".into(),
                    InputSource::ActivityOutput {
                        activity_id: "read-mail".into(),
                        name: "subject".into(),
                    },
                ),
            ]),
        };
        let resolved = resolve_invocation_args(&inv, &good, &prior).unwrap();
        assert_eq!(resolved["project"], "hover");
        assert_eq!(resolved["prompt"], "Fix login");
        assert_eq!(
            render_template("Handle: {{prompt}} in {{project}}", &resolved),
            "Handle: Fix login in hover"
        );
    }

    #[test]
    fn rejects_coordinate_only_mechanical_step() {
        let bad = Activity {
            id: "a1".into(),
            name: "Click blind".into(),
            app: "Chrome".into(),
            purpose: "Bad locator".into(),
            kind: ActivityKind::Mechanical,
            status: ActivityStatus::Active,
            inputs: vec![],
            outputs: vec![],
            steps: vec![RecordedStep {
                target: StepTarget {
                    hint_xy: Some((120.0, 240.0)),
                    ..Default::default()
                },
                action: StepAction::Click,
                irreversible: false,
                note: String::new(),
            }],
            tool_binding: None,
            example_note: String::new(),
            stale_reason: None,
            version: 1,
        };
        assert!(validate_activity(&bad).is_err());
    }

    fn field(name: &str, required: bool) -> FieldSpec {
        FieldSpec {
            name: name.into(),
            kind: FieldType::String,
            required,
            description: String::new(),
        }
    }
    fn wiring_pair() -> (TaughtFlow, Vec<Activity>) {
        let read = Activity {
            id: "read".into(),
            name: "Read".into(),
            app: "Mail".into(),
            purpose: "p".into(),
            kind: ActivityKind::Decision,
            status: ActivityStatus::Active,
            inputs: vec![],
            outputs: vec![field("task", true)],
            steps: vec![],
            tool_binding: None,
            example_note: String::new(),
            stale_reason: None,
            version: 1,
        };
        let mut type_it = read.clone();
        type_it.id = "type".into();
        type_it.kind = ActivityKind::Mechanical;
        type_it.inputs = vec![field("task", true)];
        type_it.outputs = vec![];
        type_it.steps = vec![RecordedStep {
            target: StepTarget {
                role: "AXTextField".into(),
                title: "Task".into(),
                ..Default::default()
            },
            action: StepAction::TypeText {
                value: "{{task}}".into(),
            },
            irreversible: false,
            note: String::new(),
        }];
        let flow = TaughtFlow {
            id: "f".into(),
            name: "F".into(),
            description: String::new(),
            inputs: vec![field("who", true)],
            steps: vec![
                ActivityInvocation {
                    activity_id: "read".into(),
                    args: BTreeMap::new(),
                },
                ActivityInvocation {
                    activity_id: "type".into(),
                    args: BTreeMap::from([(
                        "task".into(),
                        InputSource::ActivityOutput {
                            activity_id: "read".into(),
                            name: "task".into(),
                        },
                    )]),
                },
            ],
            source_session_id: None,
            version: 1,
            updated_at: "x".into(),
        };
        (flow, vec![read, type_it])
    }

    #[test]
    fn render_template_is_single_pass() {
        let args = json!({"a": "{{b}}", "b": "secret"})
            .as_object()
            .unwrap()
            .clone();
        assert_eq!(
            render_template("{{a}} {{b}} {{c}} {{", &args),
            "{{b}} secret {{c}} {{"
        );
    }

    #[test]
    fn wiring_accepts_a_sound_flow_and_names_each_break() {
        let (flow, acts) = wiring_pair();
        validate_wiring(&flow, &acts).unwrap();

        let mut bad = flow.clone();
        bad.steps[1].args.insert(
            "ghost".into(),
            InputSource::FlowInput { name: "who".into() },
        );
        assert!(validate_wiring(&bad, &acts).is_err(), "undeclared arg");

        let mut bad = flow.clone();
        bad.steps[1].args.insert(
            "task".into(),
            InputSource::ActivityOutput {
                activity_id: "read".into(),
                name: "nope".into(),
            },
        );
        assert!(validate_wiring(&bad, &acts).is_err(), "undeclared output");

        let mut bad = flow.clone();
        bad.steps.swap(0, 1);
        assert!(
            validate_wiring(&bad, &acts).is_err(),
            "output from a later step"
        );

        let mut bad = flow.clone();
        bad.steps[1].args.clear();
        assert!(
            validate_wiring(&bad, &acts).is_err(),
            "required input unwired"
        );

        let mut bad = flow.clone();
        bad.steps[1]
            .args
            .insert("task".into(), InputSource::FlowInput { name: "zzz".into() });
        assert!(
            validate_wiring(&bad, &acts).is_err(),
            "undeclared flow input"
        );

        let mut acts2 = acts.clone();
        acts2[1].steps[0].action = StepAction::TypeText {
            value: "{{other}}".into(),
        };
        assert!(
            validate_wiring(&flow, &acts2).is_err(),
            "undeclared placeholder"
        );
    }
}
