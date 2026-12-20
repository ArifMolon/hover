import assert from 'node:assert/strict'
import test from 'node:test'
import { readFileSync } from 'node:fs'
import { readCatalogue, providerTag } from '../public/layout.js'
import { providerPanel } from '../public/providers.js'

// Just enough of the page for the model lists and the planner form.
const nodes = new Map()
// Like a real <select>, new options reset the value to the first one.
const node = () => ({
  value: '',
  checked: false,
  hidden: false,
  html: '',
  get innerHTML() {
    return this.html
  },
  set innerHTML(html) {
    this.html = html
    this.value = html.match(/value="([^"]*)"/)?.[1] ?? ''
  },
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
  // Not the first option, so a rebuild that loses it shows.
  for (const list of lists) $(list).value = 'sol_ultrafast'
  $('#planner').value = 'codex'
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
  for (const list of ['#vessel', '#widget-planner'])
    assert.equal($(list).value, 'sol_ultrafast', 'rebuilding keeps the selection')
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

test('The widget tag and the planner read the published facts of every choice', () => {
  const published = JSON.parse(readFileSync(new URL('./fixtures/providers.json', import.meta.url), 'utf8'))
  readCatalogue({ providers: published }, { vessel: 'codex' })
  const tags = Object.fromEntries(published.map(({ id }) => [id, providerTag(id)]))
  assert.deepEqual(tags, {
    gemini: 'API',
    carbon: 'API',
    codex: 'CLI',
    claude: 'CLI',
    anthropic: 'API',
    openai: 'API',
    local: 'Local',
    compatible: 'API',
  })
  const shown = {}
  for (const { id } of published) {
    choose(id)
    shown[id] = [
      $('.planner-settings').dataset.family,
      $('#planner-billing').textContent,
      !$('#planner-key').hidden,
      !$('[data-action="models"]').hidden,
    ]
  }
  // What the interface hard-coded before the snapshot published these facts.
  assert.deepEqual(shown, {
    gemini: ['gemini', 'API billing', true, false],
    carbon: ['gemini', 'API billing', true, false],
    codex: ['codex', 'CLI account', false, true],
    claude: ['claude', 'CLI account', false, false],
    anthropic: ['claude', 'API billing', true, true],
    openai: ['codex', 'API billing', true, true],
    local: ['local', 'Loopback', false, true],
    compatible: ['compatible', 'Custom endpoint', false, true],
  })
})
