import test from 'node:test'
import assert from 'node:assert/strict'
import { clock, exact, isLiteral, stepLine, value } from '../public/taught-flows.js'

test('Exact text keeps dashes and curly quotes and escapes markup', () => {
  const title = 'Q4 – review — “VIP” <b> & "x"'
  assert.equal(exact(title), 'Q4 – review — “VIP” &lt;b&gt; &amp; &quot;x&quot;')
})
test('Only text outside {{placeholders}} counts as fixed at record time', () => {
  assert.equal(isLiteral('{{ task }}'), false)
  assert.equal(isLiteral(' {{a.b}} {{c-d}} '), false)
  assert.equal(isLiteral('Hi {{name}}'), true)
  assert.equal(isLiteral(''), false)
  assert.equal(isLiteral(undefined), false)
})
test('A step line marks fixed text and names the control', () => {
  const target = { role: 'AXTextField', title: 'Subject' }
  const fixed = stepLine({ target, action: { op: 'type_text', value: 'Hello' } })
  assert.match(fixed, /^type <mark[^>]*>Hello<\/mark> into AXTextField &#39;Subject&#39;$/)
  const input = stepLine({ target, action: { op: 'type_text', value: '{{task}}' } })
  assert.equal(input, "type <code>{{task}}</code> into AXTextField &#39;Subject&#39;")
  assert.equal(stepLine({ action: { op: 'shortcut', keys: 'Cmd+S' } }), 'press <code>Cmd+S</code>')
  assert.equal(stepLine({ action: { op: 'focus_app', app_name: 'Mail' } }), 'open Mail')
  assert.equal(stepLine({ target: { role: 'AXButton', title: 'Send' }, action: { op: 'click' } }), "click AXButton &#39;Send&#39;")
})
test('Field values follow the declared kind', () => {
  assert.equal(value({ kind: 'boolean' }, { checked: true }), true)
  assert.equal(value({ kind: 'integer' }, { value: ' 42 ' }), 42)
  assert.equal(value({ kind: 'string' }, { value: '  ' }), null)
  assert.equal(value({ kind: 'string' }, { value: ' a — b ' }), 'a — b')
})
test('The recording clock shows minutes and seconds', () => {
  assert.equal(clock(61000), '1:01')
  assert.equal(clock(undefined), '0:00')
})
