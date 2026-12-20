//! Runtime executor for taught flows (Slice 4).
//!
//! Enforces the grill decisions behind narrow traits so every safety invariant
//! is testable offline:
//! - Flat schema validation on flow inputs and activity outputs.
//! - Mechanical UI steps resolve controls by `AXRole` + `AXTitle`/`AXIdentifier`
//!   (+ window title), never by blind coordinates.
//! - `Interlock` takeover or a missing control stops immediately, marks ONLY
//!   the failing activity `stale`, and returns `NeedsRecovery` for approval.
//! - Irreversible steps and tool bindings always ask `Approve`.
//! - Decision activities receive only their own purpose, example, resolved
//!   inputs, declared output schema, and optional bound tool hints.
use crate::{
    guard::Interlock,
    sources::{Approve, Ask},
    store::Store,
    taught_flow::{
        render_template, resolve_invocation_args, validate_flat_args, Activity, ActivityKind,
        ActivityStatus, RecordedStep, StepAction, StepTarget, TaughtFlow,
    },
    taught_flow_plan::render_tool_args,
};
use anyhow::{anyhow, Result};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Resolved accessibility handle returned by the platform UI layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocatedControl {
    pub role: String,
    pub title: String,
    pub identifier: String,
    pub window_title: String,
}

/// Platform seam for verifying and executing deterministic UI steps.
pub trait UiRunner: Send + Sync {
    /// Locate a control matching `target` by AX identity (never coordinates alone).
    fn find_control<'a>(
        &'a self,
        target: &'a StepTarget,
    ) -> BoxFuture<'a, Result<Option<LocatedControl>>>;
    fn perform<'a>(
        &'a self,
        control: Option<&'a LocatedControl>,
        step: &'a RecordedStep,
        rendered_text: Option<&'a str>,
    ) -> BoxFuture<'a, Result<()>>;
}

/// Runs a tool source binding (expected to go through `Sources::call` in production).
pub trait ToolCaller: Send + Sync {
    fn call_tool<'a>(&'a self, tool_name: &'a str, args: Value) -> BoxFuture<'a, Result<Value>>;
}

/// Scoped prompt payload passed to a `decision` activity (no full screen history).
#[derive(Clone, Debug, Serialize)]
pub struct DecisionRequest {
    pub activity_id: String,
    pub name: String,
    pub app: String,
    pub purpose: String,
    pub example_note: String,
    pub inputs: Map<String, Value>,
    pub expected_outputs: Vec<crate::taught_flow::FieldSpec>,
}

/// Executes a single `decision` activity and returns a JSON object matching `outputs`.
pub trait DecisionRunner: Send + Sync {
    fn decide<'a>(&'a self, req: DecisionRequest) -> BoxFuture<'a, Result<Map<String, Value>>>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceStatus {
    Completed,
    Stale,
    Stopped,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActivityTrace {
    pub activity_id: String,
    pub name: String,
    pub kind: ActivityKind,
    pub status: TraceStatus,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum RunOutcome {
    Completed {
        flow_id: String,
        outputs: BTreeMap<String, Map<String, Value>>,
        trace: Vec<ActivityTrace>,
    },
    NeedsRecovery {
        flow_id: String,
        activity_id: String,
        reason: String,
        trace: Vec<ActivityTrace>,
    },
    Stopped {
        flow_id: String,
        reason: String,
        trace: Vec<ActivityTrace>,
    },
}

pub struct RunDeps<'a> {
    pub store: &'a Store,
    pub interlock: &'a Interlock,
    pub ui: &'a dyn UiRunner,
    pub tools: &'a dyn ToolCaller,
    pub decider: &'a dyn DecisionRunner,
    pub approver: &'a dyn Approve,
}

/// Run a saved taught flow from start to finish with strict safety checks.
pub async fn run_taught_flow(
    flow: &TaughtFlow,
    flow_inputs: &Map<String, Value>,
    deps: &RunDeps<'_>,
) -> Result<RunOutcome> {
    validate_flat_args(&flow.inputs, flow_inputs)?;

    let ticket = match deps.interlock.begin() {
        Some(t) => t,
        None => {
            return Ok(RunOutcome::Stopped {
                flow_id: flow.id.clone(),
                reason: "Another action is already running or paused".into(),
                trace: Vec::new(),
            });
        }
    };
    struct TicketGuard<'a> {
        interlock: &'a Interlock,
        ticket: u64,
    }
    impl Drop for TicketGuard<'_> {
        fn drop(&mut self) {
            self.interlock.finish(self.ticket);
        }
    }
    let _ticket_guard = TicketGuard {
        interlock: deps.interlock,
        ticket,
    };

    let mut outputs: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    let mut trace: Vec<ActivityTrace> = Vec::new();

    for invocation in &flow.steps {
        if !deps.interlock.live(ticket) {
            return Ok(RunOutcome::Stopped {
                flow_id: flow.id.clone(),
                reason: "Stopped because the user took over input".into(),
                trace,
            });
        }

        let activity = deps
            .store
            .activity(&invocation.activity_id)?
            .ok_or_else(|| anyhow!("Missing activity '{}'", invocation.activity_id))?;

        if activity.status == ActivityStatus::Stale {
            let reason = activity
                .stale_reason
                .clone()
                .unwrap_or_else(|| "Activity is marked stale and needs re-teaching".into());
            trace.push(ActivityTrace {
                activity_id: activity.id.clone(),
                name: activity.name.clone(),
                kind: activity.kind,
                status: TraceStatus::Stale,
                detail: reason.clone(),
            });
            return Ok(RunOutcome::NeedsRecovery {
                flow_id: flow.id.clone(),
                activity_id: activity.id,
                reason,
                trace,
            });
        }

        let resolved_args = resolve_invocation_args(invocation, flow_inputs, &outputs)?;
        validate_flat_args(&activity.inputs, &resolved_args)?;

        if let Some(binding) = activity.tool_binding.as_ref() {
            let tool_args = render_tool_args(binding, &resolved_args);
            if binding.irreversible {
                let ask = Ask {
                    label: format!("Run {}", binding.tool_name),
                    details: format!(
                        "Activity '{}' wants to call '{}' with {}",
                        activity.name, binding.tool_name, tool_args
                    ),
                };
                if !deps.approver.approve(&ask).await? {
                    trace.push(ActivityTrace {
                        activity_id: activity.id.clone(),
                        name: activity.name.clone(),
                        kind: activity.kind,
                        status: TraceStatus::Stopped,
                        detail: "User declined irreversible tool call".into(),
                    });
                    return Ok(RunOutcome::Stopped {
                        flow_id: flow.id.clone(),
                        reason: format!("Declined '{}'", binding.tool_name),
                        trace,
                    });
                }
            }
            let result = deps.tools.call_tool(&binding.tool_name, tool_args).await?;
            let out_map = result.as_object().cloned().unwrap_or_default();
            outputs.insert(activity.id.clone(), out_map);
            trace.push(ActivityTrace {
                activity_id: activity.id.clone(),
                name: activity.name.clone(),
                kind: activity.kind,
                status: TraceStatus::Completed,
                detail: format!("Executed tool '{}'", binding.tool_name),
            });
            continue;
        }

        match activity.kind {
            ActivityKind::Mechanical => {
                if let Some(recovery) = run_mechanical(
                    &flow.id,
                    ticket,
                    &activity,
                    &resolved_args,
                    deps,
                    &mut trace,
                )
                .await?
                {
                    return Ok(recovery);
                }
                outputs.insert(activity.id.clone(), Map::new());
            }
            ActivityKind::Decision => {
                let req = DecisionRequest {
                    activity_id: activity.id.clone(),
                    name: activity.name.clone(),
                    app: activity.app.clone(),
                    purpose: activity.purpose.clone(),
                    example_note: activity.example_note.clone(),
                    inputs: resolved_args,
                    expected_outputs: activity.outputs.clone(),
                };
                let decided = deps.decider.decide(req).await?;
                validate_flat_args(&activity.outputs, &decided)?;
                outputs.insert(activity.id.clone(), decided);
                trace.push(ActivityTrace {
                    activity_id: activity.id.clone(),
                    name: activity.name.clone(),
                    kind: ActivityKind::Decision,
                    status: TraceStatus::Completed,
                    detail: "Decision completed with scoped context".into(),
                });
            }
        }
    }

    Ok(RunOutcome::Completed {
        flow_id: flow.id.clone(),
        outputs,
        trace,
    })
}

async fn run_mechanical(
    flow_id: &str,
    ticket: u64,
    activity: &Activity,
    args: &Map<String, Value>,
    deps: &RunDeps<'_>,
    trace: &mut Vec<ActivityTrace>,
) -> Result<Option<RunOutcome>> {
    for (idx, step) in activity.steps.iter().enumerate() {
        if !deps.interlock.live(ticket) {
            trace.push(ActivityTrace {
                activity_id: activity.id.clone(),
                name: activity.name.clone(),
                kind: ActivityKind::Mechanical,
                status: TraceStatus::Stopped,
                detail: format!("User takeover before step {}", idx + 1),
            });
            return Ok(Some(RunOutcome::Stopped {
                flow_id: flow_id.to_owned(),
                reason: "Stopped because the user took over input".into(),
                trace: trace.clone(),
            }));
        }

        let located = match step.action {
            StepAction::FocusApp { .. } | StepAction::Shortcut { .. } => None,
            StepAction::Click | StepAction::TypeText { .. } => {
                if !step.target.has_ax_identity() {
                    let reason = format!(
                        "Step {} in '{}' lacks AX role/title/identifier (blind coordinate clicks are disabled)",
                        idx + 1,
                        activity.name
                    );
                    deps.store.mark_activity_stale(&activity.id, &reason)?;
                    trace.push(ActivityTrace {
                        activity_id: activity.id.clone(),
                        name: activity.name.clone(),
                        kind: ActivityKind::Mechanical,
                        status: TraceStatus::Stale,
                        detail: reason.clone(),
                    });
                    return Ok(Some(RunOutcome::NeedsRecovery {
                        flow_id: flow_id.to_owned(),
                        activity_id: activity.id.clone(),
                        reason,
                        trace: trace.clone(),
                    }));
                }
                match deps.ui.find_control(&step.target).await? {
                    Some(ctrl) => Some(ctrl),
                    None => {
                        let reason = format!(
                            "Step {} control not found ({} '{}')",
                            idx + 1,
                            step.target.role,
                            if step.target.title.is_empty() {
                                &step.target.identifier
                            } else {
                                &step.target.title
                            }
                        );
                        deps.store.mark_activity_stale(&activity.id, &reason)?;
                        trace.push(ActivityTrace {
                            activity_id: activity.id.clone(),
                            name: activity.name.clone(),
                            kind: ActivityKind::Mechanical,
                            status: TraceStatus::Stale,
                            detail: reason.clone(),
                        });
                        return Ok(Some(RunOutcome::NeedsRecovery {
                            flow_id: flow_id.to_owned(),
                            activity_id: activity.id.clone(),
                            reason,
                            trace: trace.clone(),
                        }));
                    }
                }
            }
        };

        let rendered_text = match &step.action {
            StepAction::TypeText { value } => Some(render_template(value, args)),
            _ => None,
        };

        if step.irreversible {
            let ask = Ask {
                label: format!("{} · step {}", activity.name, idx + 1),
                details: format!("Confirm irreversible step in '{}'", activity.app),
            };
            if !deps.approver.approve(&ask).await? {
                trace.push(ActivityTrace {
                    activity_id: activity.id.clone(),
                    name: activity.name.clone(),
                    kind: ActivityKind::Mechanical,
                    status: TraceStatus::Stopped,
                    detail: format!("User declined irreversible step {}", idx + 1),
                });
                return Ok(Some(RunOutcome::Stopped {
                    flow_id: flow_id.to_owned(),
                    reason: format!(
                        "Declined irreversible step {} in '{}'",
                        idx + 1,
                        activity.name
                    ),
                    trace: trace.clone(),
                }));
            }
        }

        deps.ui
            .perform(located.as_ref(), step, rendered_text.as_deref())
            .await?;
    }

    trace.push(ActivityTrace {
        activity_id: activity.id.clone(),
        name: activity.name.clone(),
        kind: ActivityKind::Mechanical,
        status: TraceStatus::Completed,
        detail: format!("Executed {} verified steps", activity.steps.len()),
    });
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taught_flow::{ActivityInvocation, FieldSpec, FieldType, InputSource, StepTarget};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    struct FakeUi {
        found: bool,
        calls: Arc<Mutex<Vec<String>>>,
    }
    impl UiRunner for FakeUi {
        fn find_control<'a>(
            &'a self,
            target: &'a StepTarget,
        ) -> BoxFuture<'a, Result<Option<LocatedControl>>> {
            let ok = self.found;
            Box::pin(async move {
                if ok {
                    Ok(Some(LocatedControl {
                        role: target.role.clone(),
                        title: target.title.clone(),
                        identifier: target.identifier.clone(),
                        window_title: target.window_title.clone(),
                    }))
                } else {
                    Ok(None)
                }
            })
        }
        fn perform<'a>(
            &'a self,
            _control: Option<&'a LocatedControl>,
            step: &'a RecordedStep,
            rendered_text: Option<&'a str>,
        ) -> BoxFuture<'a, Result<()>> {
            let log = self.calls.clone();
            let note = match rendered_text {
                Some(t) => format!("type:{t}"),
                None => format!("op:{:?}", step.action),
            };
            Box::pin(async move {
                log.lock().unwrap().push(note);
                Ok(())
            })
        }
    }

    struct FakeTools {
        calls: Arc<Mutex<Vec<(String, Value)>>>,
    }
    impl ToolCaller for FakeTools {
        fn call_tool<'a>(
            &'a self,
            tool_name: &'a str,
            args: Value,
        ) -> BoxFuture<'a, Result<Value>> {
            let log = self.calls.clone();
            let name = tool_name.to_owned();
            Box::pin(async move {
                log.lock().unwrap().push((name, args));
                Ok(json!({"launched": true}))
            })
        }
    }

    struct FakeDecider;
    impl DecisionRunner for FakeDecider {
        fn decide<'a>(
            &'a self,
            _req: DecisionRequest,
        ) -> BoxFuture<'a, Result<Map<String, Value>>> {
            Box::pin(async { Ok(json!({"task": "Fix navbar"}).as_object().unwrap().clone()) })
        }
    }

    struct FakeApprover(bool);
    impl Approve for FakeApprover {
        fn approve<'a>(&'a self, _ask: &'a Ask) -> BoxFuture<'a, Result<bool>> {
            let allow = self.0;
            Box::pin(async move { Ok(allow) })
        }
    }

    #[tokio::test]
    async fn runs_decision_then_tool_and_marks_only_missing_mechanical_activity_stale() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let interlock = Interlock::default();
        let ui_calls = Arc::new(Mutex::new(vec![]));
        let tool_calls = Arc::new(Mutex::new(vec![]));

        let read_mail = Activity {
            id: "read-mail".into(),
            name: "Read VIP mail".into(),
            app: "Mail".into(),
            purpose: "Pick the task".into(),
            kind: ActivityKind::Decision,
            status: ActivityStatus::Active,
            inputs: vec![],
            outputs: vec![FieldSpec {
                name: "task".into(),
                kind: FieldType::String,
                required: true,
                description: "Task summary".into(),
            }],
            steps: vec![],
            tool_binding: None,
            example_note: "VIP request".into(),
            stale_reason: None,
            version: 1,
        };
        let click_send = Activity {
            id: "click-send".into(),
            name: "Open Orca".into(),
            app: "Orca".into(),
            purpose: "Click new".into(),
            kind: ActivityKind::Mechanical,
            status: ActivityStatus::Active,
            inputs: vec![FieldSpec {
                name: "task".into(),
                kind: FieldType::String,
                required: true,
                description: "".into(),
            }],
            outputs: vec![],
            steps: vec![RecordedStep {
                target: StepTarget {
                    role: "AXButton".into(),
                    title: "New task".into(),
                    ..Default::default()
                },
                action: StepAction::TypeText {
                    value: "{{task}}".into(),
                },
                irreversible: false,
                note: String::new(),
            }],
            tool_binding: None,
            example_note: String::new(),
            stale_reason: None,
            version: 1,
        };
        store.save_activity(&read_mail).unwrap();
        store.save_activity(&click_send).unwrap();

        let flow = TaughtFlow {
            id: "f1".into(),
            name: "Mail to Orca".into(),
            description: "".into(),
            inputs: vec![],
            steps: vec![
                ActivityInvocation {
                    activity_id: "read-mail".into(),
                    args: BTreeMap::new(),
                },
                ActivityInvocation {
                    activity_id: "click-send".into(),
                    args: BTreeMap::from([(
                        "task".into(),
                        InputSource::ActivityOutput {
                            activity_id: "read-mail".into(),
                            name: "task".into(),
                        },
                    )]),
                },
            ],
            source_session_id: None,
            version: 1,
            updated_at: "2026-12-20T03:00:00Z".into(),
        };
        store.save_taught_flow(&flow).unwrap();

        // Missing AX control marks ONLY click-send stale; read-mail stays active.
        let deps = RunDeps {
            store: &store,
            interlock: &interlock,
            ui: &FakeUi {
                found: false,
                calls: ui_calls.clone(),
            },
            tools: &FakeTools {
                calls: tool_calls.clone(),
            },
            decider: &FakeDecider,
            approver: &FakeApprover(true),
        };
        let outcome = run_taught_flow(&flow, &Map::new(), &deps).await.unwrap();
        assert!(
            matches!(outcome, RunOutcome::NeedsRecovery { activity_id, .. } if activity_id == "click-send")
        );
        assert_eq!(
            store.activity("read-mail").unwrap().unwrap().status,
            ActivityStatus::Active
        );
        assert_eq!(
            store.activity("click-send").unwrap().unwrap().status,
            ActivityStatus::Stale
        );
        assert!(ui_calls.lock().unwrap().is_empty());

        // Switching to a tool binding works end-to-end when approved.
        let mut launch_tool = click_send.clone();
        launch_tool.id = "launch-tool".into();
        launch_tool.status = ActivityStatus::Active;
        launch_tool.tool_binding = Some(crate::taught_flow::ToolBinding {
            tool_name: "orca_launch_agent".into(),
            arg_map: BTreeMap::from([("prompt".into(), "{{task}}".into())]),
            irreversible: true,
        });
        store.save_activity(&launch_tool).unwrap();
        let mut flow2 = flow.clone();
        flow2.steps[1].activity_id = "launch-tool".into();

        let denied = RunDeps {
            store: &store,
            interlock: &interlock,
            ui: &FakeUi {
                found: true,
                calls: ui_calls.clone(),
            },
            tools: &FakeTools {
                calls: tool_calls.clone(),
            },
            decider: &FakeDecider,
            approver: &FakeApprover(false),
        };
        assert!(matches!(
            run_taught_flow(&flow2, &Map::new(), &denied).await.unwrap(),
            RunOutcome::Stopped { .. }
        ));
        assert!(tool_calls.lock().unwrap().is_empty());

        let allowed = RunDeps {
            approver: &FakeApprover(true),
            ..denied
        };
        assert!(matches!(
            run_taught_flow(&flow2, &Map::new(), &allowed)
                .await
                .unwrap(),
            RunOutcome::Completed { .. }
        ));
        assert_eq!(tool_calls.lock().unwrap().len(), 1);
        assert_eq!(tool_calls.lock().unwrap()[0].1["prompt"], "Fix navbar");
    }
}
