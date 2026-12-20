import { test } from 'node:test'
import assert from 'node:assert/strict'
import { promisify } from 'node:util'
import { execFile } from 'node:child_process'
import { mkdtemp, mkdir, readdir, readFile, rm, stat, writeFile } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import { tmpdir } from 'node:os'
import { loadPack } from '../packs/load.mjs'

const run = promisify(execFile)
const mac = { skip: process.platform !== 'darwin' }
async function temp(t) {
  const dir = await mkdtemp(join(tmpdir(), 'pack-'))
  t.after(() => rm(dir, { recursive: true, force: true }))
  return dir
}
async function build(t, ...args) {
  const dir = await temp(t)
  await run(process.execPath, [resolve('scripts/build.mjs'), '--stage', dir, ...args])
  const dist = join(dir, 'dist')
  const files = {}
  for (const name of await readdir(dist)) files[name] = await readFile(join(dist, name))
  return files
}
const text = (files) =>
  Object.entries(files)
    .filter(([name]) => /\.(js|html)$/.test(name))
    .map(([, bytes]) => bytes.toString())
    .join('\n')

test('The default pack is the committed Hover identity', async () => {
  const pack = await loadPack()
  const config = JSON.parse(await readFile('src-rust/tauri.conf.json', 'utf8'))
  assert.equal(pack.productName, config.productName)
  assert.equal(pack.identifier, config.identifier)
  assert.equal(pack.icon, null)
  await assert.rejects(loadPack('absent'), /Unknown pack/)
  await assert.rejects(loadPack('../hover'), /Unknown pack/)
})

test('Naming the default pack changes no asset', async (t) => {
  const [plain, named] = await Promise.all([build(t), build(t, '--pack', 'hover')])
  assert.deepEqual(named, plain)
})

test('The sohi pack renames the interface and its logo', async (t) => {
  const files = await build(t, '--pack', 'sohi')
  const all = text(files)
  assert.match(files['index.html'].toString(), /<title>Sohi<\/title>/)
  assert.match(all, /Quit Sohi/)
  // The one survivor names the export folder that Rust creates.
  assert.deepEqual(all.match(/.{3}\bHover\b/g), ['B7 Hover'])
  assert.match(files['brand.svg'].toString(), /data:image\/png;base64,/)
})

test('The sohi pack renders its own icon set', async (t) => {
  const out = await temp(t)
  const committed = await readFile('src-rust/icons/icon.png')
  await run(process.execPath, [resolve('scripts/icons.mjs'), '--pack', 'sohi', '--out', out])
  for (const file of ['icon.png', 'icon.ico', 'icon.icns', 'active.png'])
    assert((await stat(join(out, file))).size > 1000, file)
  assert.deepEqual(await readFile('src-rust/icons/icon.png'), committed)
  await assert.rejects(run(process.execPath, [resolve('scripts/icons.mjs'), '--pack', 'sohi']), /--out/)
})

test('Each pack has its own signing pin', mac, async (t) => {
  const home = await temp(t)
  const pin = join(home, 'Library/Application Support/Sohi Signing')
  await mkdir(pin, { recursive: true })
  await writeFile(join(pin, 'identity.sha1'), 'invalid')
  const select = (args, signer) => {
    const env = { ...process.env, HOME: home }
    delete env.HOVER_SIGN_IDENTITY
    if (signer) env.HOVER_SIGN_IDENTITY = signer
    return run('python3', ['scripts/macos-signing.py', ...args, 'select'], { env })
  }
  assert.equal((await select([], '-')).stdout, '-\n')
  await assert.rejects(select(['--pack', 'sohi'], '-'), /stable Sohi builds/)
  await assert.rejects(select(['--pack', 'sohi']), /pinned Sohi key/)
  await assert.rejects(select([]), /macos-signing\.py init once/)
})

test('The app build rejects an unknown pack before doing any work', mac, async () => {
  await assert.rejects(run('bash', ['scripts/build-macos-app.sh', '--pack', 'absent']), /Unknown pack/)
  await assert.rejects(run('bash', ['scripts/build-macos-app.sh', '--pack']), /Usage:/)
})

test('A tenant pack carries its tenant and admin; a plain pack has neither', async (t) => {
  const myra = await loadPack('myra')
  assert.equal(myra.productName, 'Myra Agent')
  assert.equal(myra.identifier, 'com.semroi.myra-agent')
  assert.equal(myra.tenant, 'myra-dental')
  assert.equal(myra.admin, 'http://127.0.0.1:8787')
  for (const id of ['hover', 'sohi']) {
    const plain = await loadPack(id)
    assert.equal(plain.tenant, null)
    assert.equal(plain.admin, null)
  }
  // A scratch pack beside the real ones, removed after the test.
  const dir = new URL('../packs/zz-tenant-test/', import.meta.url)
  t.after(() => rm(dir, { recursive: true, force: true }))
  await mkdir(dir)
  const write = (fields) =>
    writeFile(new URL('pack.json', dir), JSON.stringify({ productName: 'Test', identifier: 'a.b', ...fields }))
  for (const tenant of ['Myra', 'a b', '../x', '', 'x'.repeat(41), 7]) {
    await write({ tenant, admin: 'https://admin.example' })
    await assert.rejects(loadPack('zz-tenant-test'), /Invalid tenant/, String(tenant))
  }
  for (const admin of ['http://admin.example', 'ftp://127.0.0.1', 'https://', 'not a url', 'http://127.0.0.1.evil']) {
    await write({ tenant: 'x', admin })
    await assert.rejects(loadPack('zz-tenant-test'), /Invalid admin/, admin)
  }
  await write({ tenant: 'x' })
  await assert.rejects(loadPack('zz-tenant-test'), /Invalid admin/)
  await write({ admin: 'https://admin.example' })
  await assert.rejects(loadPack('zz-tenant-test'), /Invalid tenant/)
  await write({ tenant: 'x', admin: 'https://admin.example/' })
  assert.equal((await loadPack('zz-tenant-test')).admin, 'https://admin.example')
})
