import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { readCatalogue, providers, providerShort, providerDescriptions } from '../public/layout.js'
import { tools, toolFace, readTools } from '../public/voice-tools.js'
import { DuplexPeer } from '../public/duplex.js'
import { voiceLine, voiceToolName } from '../public/voice-receipts.js'

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8')
// The Rust golden test writes this, so both sides check one contract.
const published = JSON.parse(read('../src-rust/tests/fixtures/tool-catalogue.json')).catalogue.tools

test('A snapshot without the catalogue leaves the interface usable', () => {
  readCatalogue(undefined)
  readCatalogue({}, { vessel: 'gemini' })
  assert.deepEqual(tools, [])
  assert.deepEqual(providers, { gemini: 'gemini' })
  assert.equal(voiceToolName('save_memory'), 'Tool')
})

test('Duplex reads the live client tool list, not a copy from load', async () => {
  const sent = []
  const peer = new DuplexPeer({
    id: 'test',
    media: { getAudioTracks: () => [{}] },
    send: async (op, data) => sent.push(data.name),
  })
  peer.muted = false
  const call = () => peer.invoke({ name: 'water_plants', call_id: 'a' })
  await call()
  assert.deepEqual(sent, [])
  readTools([{ name: 'water_plants', label: 'Water', icon: 'globe', reach: 'voice' }])
  await call()
  assert.deepEqual(sent, ['water_plants'])
  readTools([])
})

test('Names, icons, tool lists and provider labels come from the snapshot', () => {
  const orca = { name: 'orca_status', label: 'Orca', icon: 'wrench', reach: 'native' }
  const extra = { name: 'water_plants', label: 'Water', icon: 'globe', reach: 'voice', added: 1 }
  const list = tools
  readCatalogue({
    tools: [...published, orca, extra],
    providers: [
      { id: 'gemini', label: 'Neon label', short: 'Neon', description: 'About Neon' },
      { id: 'unheard_of', label: 'New', short: 'x', description: 'x' },
    ],
    added: true,
  })
  assert.equal(tools, list)
  assert.deepEqual(tools, [
    ...published.filter((t) => t.reach === 'voice').map((t) => t.name),
    'water_plants',
  ])
  assert.equal(toolFace('save_memory').icon, 'stack')
  assert.equal(voiceToolName('orca_status'), 'Orca')
  assert.equal(voiceLine({ type: 'tool_cancelled', name: 'orca_status' }).text, 'Orca cancelled')
  assert.equal(voiceToolName('pause_or_stop_agent'), 'Tool')
  assert.equal(voiceToolName('__proto__'), 'Tool')
  assert.equal(providers.gemini, 'Neon label')
  assert.equal(providerShort.gemini, 'Neon')
  assert.equal(providerDescriptions.gemini, 'About Neon')
  assert.deepEqual(Object.keys(providers), ['gemini', 'unheard_of'])
})

test('Every published icon is in the sprite', () => {
  const sprite = read('./build.mjs').match(/const icons =\s*'([^']+)'/)[1].split(' ')
  for (const { icon } of published) assert(sprite.includes(icon), icon)
})
