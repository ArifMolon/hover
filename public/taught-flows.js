import { $, icon, safe } from "./layout.js";

// Taught flows on the Memory page: record a demonstration, review the draft
// the execution model makes of it, save it, and run it again.
const clock = (ms) => {
  const s = Math.floor((ms || 0) / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};
const kinds = { mechanical: "Mechanical", decision: "Decision" };

function value(field, input) {
  if (field.kind === "boolean") return input.checked;
  const raw = input.value.trim();
  if (raw === "") return null;
  if (field.kind === "integer" || field.kind === "number") return Number(raw);
  return raw;
}

export function taughtFlows({ send, notify, protect, ask }) {
  let status = { state: "idle" },
    draft = null,
    library = null,
    timer = null,
    outcome = "";
  const root = () => $("#taught-body");

  function recorder() {
    const s = status.state;
    if (s === "recording" || s === "paused")
      return `<div class="button-row record-bar" role="group" aria-label="Recording">
        <span class="rec ${s}" aria-live="polite">${s === "recording" ? "● REC" : "Paused"} ${clock(status.elapsed_ms)} · ${status.events} events</span>
        <button type="button" class="soft" data-tf="${s === "recording" ? "pause" : "resume"}">${icon(s === "recording" ? "pause" : "play")} ${s === "recording" ? "Pause" : "Resume"}</button>
        <button type="button" class="primary" data-tf="stop">${icon("stop")} Stop</button>
      </div>`;
    if (s === "stopped" && !draft)
      return `<form class="panel form-panel" id="tf-note">
        <label for="tf-summary">What did you just show? (optional)</label>
        <textarea id="tf-summary" rows="2" maxlength="1200" placeholder="For example: read the VIP mail and start an Orca task for it"></textarea>
        <div class="button-row"><span class="hint">${status.events} events recorded${status.dropped_private ? `, ${status.dropped_private} private skipped` : ""}.</span>
          <button type="button" class="soft push" data-tf="discard">Discard</button>
          <button class="primary">Review ${icon("arrow-right")}</button></div>
      </form>`;
    return `<div class="button-row"><span class="hint">Show Hover a task once in other apps. Password fields and private windows are skipped.</span>
      <button type="button" class="primary push" data-tf="start">${icon("circle")} Record</button></div>`;
  }

  function review() {
    if (!draft) return "";
    const acts = draft.activities
      .map(
        (a, i) => `<li class="result-row workflow-row"><div>
          <input aria-label="Activity name" data-act="${i}" data-field="name" value="${safe(a.name)}" maxlength="120">
          <small>${safe(a.app)} · ${safe(a.purpose)}${a.tool_binding ? ` · tool ${safe(a.tool_binding.tool_name)}${a.tool_binding.irreversible ? " (asks first)" : ""}` : ` · ${a.steps.length} steps`}</small></div>
          <select aria-label="Activity kind" data-act="${i}" data-field="kind">${Object.entries(
            kinds,
          )
            .map(
              ([k, label]) =>
                `<option value="${k}"${a.kind === k ? " selected" : ""}>${label}</option>`,
            )
            .join("")}</select></li>`,
      )
      .join("");
    const warnings = draft.warnings?.length
      ? `<ul class="hint">${draft.warnings.map((w) => `<li>${safe(w)}</li>`).join("")}</ul>`
      : "";
    return `<form class="panel form-panel" id="tf-review"><h2>Review the taught flow</h2>
      <label for="tf-name">Name</label><input id="tf-name" maxlength="120" required value="${safe(draft.flow.name)}">
      <p class="hint">${safe(draft.flow.description || "")}</p>
      ${draft.flow.inputs.length ? `<p><b>Asks for</b> ${draft.flow.inputs.map((f) => safe(f.name)).join(", ")}</p>` : ""}
      <ol class="taught-activities">${acts}</ol>${warnings}
      <details><summary>Edit as JSON</summary><textarea id="tf-json" rows="10" spellcheck="false">${safe(JSON.stringify(draft, null, 2))}</textarea></details>
      <div class="button-row"><button type="button" class="soft" data-tf="discard">Discard</button><button class="primary push">Save flow</button></div>
    </form>`;
  }

  function flows() {
    if (!library) return '<p class="hint">Loading taught flows…</p>';
    if (!library.flows.length)
      return '<p class="hint">No taught flows yet.</p>';
    const stale = new Set(
      library.activities.filter((a) => a.status === "stale").map((a) => a.id),
    );
    return library.flows
      .map((f) => {
        const broken = f.steps.some((s) => stale.has(s.activity_id));
        const fields = f.inputs
          .map(
            (x) =>
              `<label>${safe(x.name)}${x.required ? "" : " (optional)"}<input data-input="${safe(x.name)}" ${x.kind === "boolean" ? 'type="checkbox"' : x.kind === "string" ? "" : 'type="number"'} ${x.required && x.kind !== "boolean" ? "required" : ""} placeholder="${safe(x.description || "")}"></label>`,
          )
          .join("");
        return `<article class="result-row workflow-row"><details><summary>${safe(f.name)}${broken ? " · needs re-teaching" : ""}</summary>
          <p>${safe(f.description || "")}</p>
          <form class="tf-run" data-flow="${safe(f.id)}">${fields}<div class="button-row">
            <button type="button" class="soft" data-tf="delete" data-flow="${safe(f.id)}" aria-label="Delete ${safe(f.name)}">${icon("trash")}</button>
            <button class="primary push">${icon("play")} Run</button></div></form></details></article>`;
      })
      .join("");
  }

  function render() {
    const body = root();
    if (!body) return;
    body.innerHTML =
      recorder() +
      review() +
      (outcome
        ? `<p class="hint" aria-live="polite">${safe(outcome)}</p>`
        : "") +
      `<div id="taught-flows" aria-live="polite">${flows()}</div>`;
  }

  function poll() {
    clearInterval(timer);
    timer = null;
    if (status.state !== "recording" && status.state !== "paused") return;
    timer = setInterval(async () => {
      try {
        status = await send("record", { action: "status" });
        render();
        if (status.state !== "recording" && status.state !== "paused") poll();
      } catch {
        poll();
      }
    }, 1000);
  }

  async function record(action, extra = {}) {
    status = await send("record", { action, ...extra });
    if (action === "discard") draft = null;
    render();
    poll();
  }

  function readReview(form) {
    const json = form.querySelector("#tf-json");
    let next = draft;
    if (json && json.value.trim() !== JSON.stringify(draft, null, 2).trim())
      next = JSON.parse(json.value);
    else {
      next = structuredClone(draft);
      next.flow.name = form.querySelector("#tf-name").value.trim();
      for (const input of form.querySelectorAll("[data-act]"))
        next.activities[Number(input.dataset.act)][input.dataset.field] =
          input.value;
    }
    return next;
  }

  async function run(form) {
    const flow = library.flows.find((f) => f.id === form.dataset.flow);
    if (!flow) return;
    const inputs = {};
    for (const field of flow.inputs) {
      const input = form.querySelector(
        `[data-input="${CSS.escape(field.name)}"]`,
      );
      const v = value(field, input);
      if (v !== null) inputs[field.name] = v;
    }
    outcome = `Running ${flow.name}…`;
    render();
    const result = await send("run_taught_flow", { id: flow.id, inputs });
    outcome =
      result.outcome === "completed"
        ? `${flow.name} finished.`
        : result.outcome === "needs_recovery"
          ? `${flow.name} stopped: ${result.reason}. Record that part again.`
          : `${flow.name} stopped: ${result.reason}.`;
    await refresh();
  }

  async function refresh() {
    try {
      [status, library] = await Promise.all([
        send("record", { action: "status" }),
        send("taught_flows", { action: "list" }),
      ]);
    } finally {
      render();
      poll();
    }
  }

  document.addEventListener("click", (e) => {
    const b = e.target.closest("[data-tf]");
    if (!b || !root()?.contains(b)) return;
    const action = b.dataset.tf;
    if (action === "delete")
      return protect(b, async () => {
        if (
          !(await ask(
            "Delete this taught flow?",
            "Its activities stay available to other flows.",
            "Delete",
          ))
        )
          return;
        await send("taught_flows", { action: "delete", id: b.dataset.flow });
        await refresh();
      });
    protect(b, () => record(action));
  });
  document.addEventListener("submit", (e) => {
    const form = e.target;
    if (!root()?.contains(form)) return;
    e.preventDefault();
    const button = form.querySelector("button.primary");
    if (form.id === "tf-note")
      return protect(button, async () => {
        const text = form.querySelector("#tf-summary").value.trim();
        if (text) await send("record", { action: "note", text });
        outcome = "Making a draft from your recording…";
        render();
        try {
          draft = await send("record_draft", { id: status.id });
        } finally {
          outcome = "";
          render();
        }
      });
    if (form.id === "tf-review")
      return protect(button, async () => {
        const next = readReview(form);
        await send("taught_flows", { action: "save", draft: next });
        await send("record", { action: "discard" });
        draft = null;
        notify(`Saved ${next.flow.name}.`);
        await refresh();
      });
    if (form.classList.contains("tf-run"))
      return protect(button, () => run(form));
  });
  return { refresh };
}
