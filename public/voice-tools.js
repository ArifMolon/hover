// The tool facts the native side publishes in the snapshot's `catalogue`.
// `tools` is the client tool list, empty until the first snapshot. Read it
// when needed: `readTools` refills it in place.
export const tools = []
const faces = new Map()
export const toolFace = (name) => faces.get(name)
export function readTools(list) {
  if (!Array.isArray(list)) return
  faces.clear()
  for (const { name, label, icon } of list) faces.set(name, { label, icon })
  tools.splice(0, tools.length, ...list.filter((t) => t.reach === 'voice').map((t) => t.name))
}
