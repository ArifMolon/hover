import test from 'node:test'
import assert from 'node:assert/strict'
import { memoryRow, forgetId, memoryNote, withOwner, memorySource, forgetText } from '../public/console.js'

const forgetClass = (html) => html.match(/class="icon-button (forget-[^"]*)"/)?.[1]

test('A memory hit keeps its id as given, a number or a source-prefixed string', () => {
  for (const id of [7, 'team:x/1.md']) {
    const cls = forgetClass(memoryRow({ id, body: 'fact', at: '' }))
    assert.equal(forgetId(cls), id)
  }
})
test('A read-only hit has no forget button and its text is escaped', () => {
  const html = memoryRow({ id: 'knowledge:shop/a.md', body: '<b>Project shop</b>', at: '', read_only: true })
  assert.equal(forgetClass(html), undefined)
  assert(!html.includes('data-action="forget"'))
  assert(html.includes('&lt;b&gt;Project shop&lt;/b&gt;'))
})

// Story 36: the row and the forget dialog name where the hit lives; a
// Honcho hit's dialog says it deletes from Honcho, not from this device.
test('The forget dialog names the source of the hit', () => {
  assert.equal(memorySource(7), 'This device')
  assert.equal(memorySource('honcho:c_1-A'), 'Honcho')
  assert.equal(memorySource('team:x/1.md'), 'team')
  assert.match(forgetText(7), /from this device/)
  assert.equal(
    forgetText('honcho:c_1-A'),
    'This deletes it from Honcho, which your other assistants share. It cannot be undone.',
  )
  assert.match(forgetText('team:x/1.md'), /from team\./)
  const row = memoryRow({ id: 'honcho:c_1-A', body: 'Prefers tea', at: '' })
  assert(row.includes('<small>Honcho · '), row)
})

// app.js cannot load in Node (Tauri and the DOM), so the reply text that
// answer() shows is taken from its source and run on its own.
test('A saved memory shows its sentence, else "Memory saved"', async () => {
  const { readFileSync } = await import('node:fs')
  const { runInNewContext } = await import('node:vm')
  const source = readFileSync(new URL('../public/app.js', import.meta.url), 'utf8')
  const body = source.slice(source.indexOf('function answer(payload)'))
  const expression = body.match(/const text =\s*([\s\S]*?)\n\s*if \(!text/)[1]
  const shown = (payload) => runInNewContext(expression, { payload })
  assert.equal(
    shown({ saved: true, message: "Honcho'ya ulaşamadım, bu cihaza kaydettim." }),
    "Honcho'ya ulaşamadım, bu cihaza kaydettim.",
  )
  assert.equal(shown({ saved: true, message: 'I saved the last result: 42 s' }), 'I saved the last result: 42 s')
  assert.equal(shown({ saved: true, id: 1 }), 'Memory saved')
  assert.equal(shown({ message: 'What should I save?' }), 'What should I save?')
})

// The voice receipt names the memory owner from the route event; the run
// path's trace line names owner, op and who decided.
test('A memory receipt names the owner, a fallback and a save after the read', async () => {
  const { readFileSync } = await import('node:fs')
  const { runInNewContext } = await import('node:vm')
  const source = readFileSync(new URL('../public/app.js', import.meta.url), 'utf8')
  const code = source.slice(source.indexOf('const memoryOwners'), source.indexOf('let memoryRoute'))
  const ctx = { memoryNote }
  runInNewContext(code + '\nthis.memoryReceipt = memoryReceipt', ctx)
  const receipt = (route) => 'Searched Memory' + ctx.memoryReceipt(route)
  assert.equal(receipt({ owner: 'honcho', op: 'read', by: 'rule' }), 'Searched Memory · Honcho')
  assert.equal(receipt({ owner: 'all', op: 'read' }), 'Searched Memory · all sources')
  assert.equal(receipt({ owner: 'honcho', op: 'write', fallback: 'local' }), 'Searched Memory · Honcho, kept on this device')
  assert.equal(
    receipt({ owner: 'knowledge', op: 'read', then_save: { owner: 'honcho', op: 'write' } }),
    'Searched Memory · Project knowledge · saved to Honcho',
  )
  assert.equal(
    receipt({ owner: 'knowledge', then_save: { owner: 'honcho', fallback: 'local' } }),
    'Searched Memory · Project knowledge · saved to Honcho, kept on this device',
  )
  assert.equal(
    receipt({ owner: 'knowledge', then_save: { owner: 'honcho', saved: false } }),
    'Searched Memory · Project knowledge',
  )
  assert.equal(receipt(null), 'Searched Memory')
  assert.equal(receipt({ owner: '<b>' }), 'Searched Memory')

  assert.equal(ctx.memoryNote({ memory: [] }), '')
  assert.equal(ctx.memoryNote(undefined), '')
  const note = ctx.memoryNote({
    memory: ['knowledge · read · local rule project knowledge', 'honcho · write · local rule project knowledge'],
  })
  assert(note.includes('Memory: knowledge · read · local rule project knowledge; honcho · write'), note)
  assert(!ctx.memoryNote({ memory: ['<img>'] }).includes('<img>'))
})

// A typed read that also saved (row 60) shows the hits, then where the
// summary went; a read that found nothing shows its own sentence.
test('A read that saved shows its hits and then its sentence', async () => {
  const { readFileSync } = await import('node:fs')
  const { runInNewContext } = await import('node:vm')
  const source = readFileSync(new URL('../public/app.js', import.meta.url), 'utf8')
  const body = source.slice(source.indexOf('function answer(payload)'))
  const expression = body.match(/const text =\s*([\s\S]*?)\n\s*if \(!text/)[1]
  const shown = (payload) => runInNewContext(expression, { payload })
  const hits = [{ body: 'Project A: Storage' }, { body: 'Project A: Receipts' }]
  assert.equal(
    shown({ matches: hits, saved: true, message: "2 sonuç buldum. Honcho'ya ulaşamadım, bu cihaza kaydettim." }),
    "Project A: Storage\nProject A: Receipts\n\n2 sonuç buldum. Honcho'ya ulaşamadım, bu cihaza kaydettim.",
  )
  assert.equal(
    shown({ matches: hits, message: 'Found 2 matches, but I could not save the summary.' }),
    'Project A: Storage\nProject A: Receipts\n\nFound 2 matches, but I could not save the summary.',
  )
  assert.equal(shown({ matches: hits }), 'Project A: Storage\nProject A: Receipts')
  assert.equal(
    shown({ matches: [], message: 'I found nothing, so nothing was saved to Honcho.' }),
    'I found nothing, so nothing was saved to Honcho.',
  )
  assert.equal(shown({ matches: [] }), 'No matching memories')
})

// The console window shows the same owner on its voice receipt as the widget.
test('A voice memory receipt carries the owner the shell attached', () => {
  const line = { role: 'tool', final: true, tone: 'success', text: 'Searched Memory' }
  assert.equal(withOwner(line, { receiptNote: ' · Honcho' }).text, 'Searched Memory · Honcho')
  assert.equal(withOwner(line, {}).text, 'Searched Memory')
  assert.equal(withOwner(null, { receiptNote: ' · Honcho' }), null)
  const said = { role: 'agent', text: 'Hi' }
  assert.equal(withOwner(said, { receiptNote: ' · Honcho' }).text, 'Hi')
})

test('The shell attaches the route owner to the next memory tool result, once', async () => {
  const { readFileSync } = await import('node:fs')
  const { runInNewContext } = await import('node:vm')
  const source = readFileSync(new URL('../public/app.js', import.meta.url), 'utf8')
  const code = source.slice(source.indexOf('const memoryOwners'), source.indexOf('function speechInFeed'))
  const ctx = {}
  runInNewContext(
    code +
      `
memoryRoute = { owner: 'knowledge', op: 'read', then_save: { owner: 'honcho', op: 'write' } }
this.other = noteMemoryOwner({ type: 'tool', name: 'inspect_screen', ok: true })
this.first = noteMemoryOwner({ type: 'tool', name: 'recall_memory', ok: true, receipt: 'searched' })
this.second = noteMemoryOwner({ type: 'tool', name: 'recall_memory', ok: true })
memoryRoute = { owner: 'honcho' }
this.stopped = noteMemoryOwner({ type: 'tool', name: 'save_memory', ok: false })
this.after = noteMemoryOwner({ type: 'tool', name: 'save_memory', ok: true })
memoryRoute = { owner: 'local', op: 'delete', also_read: 'honcho' }
this.forgot = noteMemoryOwner({ type: 'tool', name: 'forget_memory', ok: true })
this.brushed = noteMemoryOwner({ type: 'tool', name: 'save_memory', ok: true })`,
    ctx,
  )
  assert.equal(ctx.other.receiptNote, undefined)
  assert.equal(ctx.first.receiptNote, ' · Project knowledge · saved to Honcho')
  assert.equal(ctx.first.receipt, 'searched')
  assert.equal(ctx.second.receiptNote, undefined)
  assert.equal(ctx.stopped.receiptNote, undefined)
  assert.equal(ctx.after.receiptNote, undefined)
  // P-2: a forget shows where it searched and leaves nothing for the next
  // memory tool, here a save that saved nothing and sent no route.
  assert.equal(ctx.forgot.receiptNote, ' · this device and Honcho')
  assert.equal(ctx.brushed.receiptNote, undefined)
})
