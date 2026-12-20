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
