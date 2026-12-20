// The tool facts the native side publishes in the snapshot's `catalogue`.
// `tools` is the client tool list. It starts with a seed because duplex.js
// copies it at load, before the first snapshot; a test compares the seed
// with the native catalogue.
export const tools = [
  'run_desktop_task',
  'research_with_firecrawl',
  'inspect_screen',
  'recall_memory',
  'save_memory',
  'pause_or_stop_agent',
]
const faces = new Map()
export const toolFace = (name) => faces.get(name)
export function readTools(list) {
  if (!Array.isArray(list)) return
  faces.clear()
  for (const { name, label, icon } of list) faces.set(name, { label, icon })
  tools.splice(0, tools.length, ...list.filter((t) => t.reach === 'voice').map((t) => t.name))
}
