import assert from 'node:assert/strict'
import test from 'node:test'
import { readCatalogue } from '../public/layout.js'
import { providerPanel } from '../public/providers.js'

// Just enough of the page for the model lists and the planner form.
const nodes = new Map()
const node = () => ({
  value: '',
  checked: false,
  hidden: false,
  innerHTML: '',
  textContent: '',
  dataset: {},
  querySelector: () => node(),
  closest: () => node(),
})
const $ = (s) => nodes.get(s) ?? nodes.set(s, node()).get(s)
globalThis.document = { querySelector: $, querySelectorAll: () => [] }
$('#codex_preset').value = 'standard'

const lists = ['#vessel', '#widget-planner', '#planner']
const form = providerPanel({ current: () => ({ prefs: {}, keys: {} }) })
const choose = (id) => {
  $('#planner').value = id
  form.update()
}
const entry = (id, facts) => ({ id, label: id + ' label', short: id, description: 'About ' + id, ...facts })

test('A snapshot without the catalogue still lists and shows the current choice', () => {
  readCatalogue(undefined, { vessel: 'codex' })
  for (const list of lists) assert.match($(list).innerHTML, /value="codex"/)
  choose('codex')
  assert.equal($('#planner-key').hidden, false)
  assert.equal($('[data-action="models"]').hidden, false)
  assert.equal($('#planner-billing').textContent, '')
})

test('A choice the snapshot adds needs no interface edit', () => {
  $('#vessel').value = 'codex'
  readCatalogue(
    {
      providers: [
        entry('codex', { family: 'codex', billing: 'account', needs_key: false, lists_models: true }),
        entry('gemini_test', { family: 'gemini', billing: 'api', needs_key: true, lists_models: false }),
      ],
    },
    { vessel: 'codex' },
  )
  for (const list of lists) assert.match($(list).innerHTML, /value="gemini_test">gemini_test label</)
  assert.equal($('#vessel').value, 'codex', 'rebuilding keeps the selection')
  choose('gemini_test')
  assert.equal($('#planner-key').hidden, false)
  assert.equal($('[data-action="models"]').hidden, true)
  assert.equal($('.planner-settings').dataset.family, 'gemini')
  assert.equal($('#planner-billing').textContent, 'API billing')
  assert.equal($('#planner-hint').textContent, 'About gemini_test')
  choose('codex')
  assert.equal($('#planner-key').hidden, true)
  assert.equal($('[data-action="models"]').hidden, false)
  assert.equal($('#planner-billing').textContent, 'CLI account')
})
