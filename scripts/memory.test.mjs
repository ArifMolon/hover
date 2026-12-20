import test from 'node:test'
import assert from 'node:assert/strict'
import { memoryRow, forgetId } from '../public/console.js'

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
