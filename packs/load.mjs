// A pack is the visible face chosen at build time. See packs/README.md.
import { readFile } from 'node:fs/promises'
import { fileURLToPath, pathToFileURL } from 'node:url'

export const DEFAULT_PACK = 'hover'

export async function loadPack(id = DEFAULT_PACK) {
  if (!/^[a-z0-9-]+$/.test(id ?? '')) throw Error('Unknown pack ' + id)
  const dir = new URL(id + '/', import.meta.url)
  const text = await readFile(new URL('pack.json', dir), 'utf8').catch(() => {
    throw Error('Unknown pack ' + id)
  })
  const { productName, identifier, icon, tenant = null, admin = null } = JSON.parse(text)
  // Both values reach shell paths, XML and replacement strings.
  if (!/^[A-Za-z][A-Za-z0-9 -]{0,30}$/.test(productName)) throw Error('Invalid productName in ' + id)
  if (!/^[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+$/.test(identifier)) throw Error('Invalid identifier in ' + id)
  // A tenant pack names the admin it asks for settings; both are compiled in.
  if (tenant !== null || admin !== null) {
    if (typeof tenant !== 'string' || !/^[a-z0-9-]{1,40}$/.test(tenant)) throw Error('Invalid tenant in ' + id)
    if (!adminUrl(admin)) throw Error('Invalid admin in ' + id)
  }
  return {
    id,
    productName,
    identifier,
    icon: icon ? fileURLToPath(new URL(icon, dir)) : null,
    tenant,
    admin: admin && admin.replace(/\/+$/, ''),
  }
}

// https, or http to this machine only (the local fixture admin).
function adminUrl(text) {
  if (typeof text !== 'string' || !URL.canParse(text)) return false
  const url = new URL(text)
  if (url.username || url.password || url.search || url.hash || !url.hostname) return false
  return url.protocol === 'https:' || (url.protocol === 'http:' && url.hostname === '127.0.0.1')
}

// The pack icon on the macOS tile grid, as the console logo and the Dock artwork.
export async function packArt(pack, overlay = '') {
  const png = (await readFile(pack.icon)).toString('base64')
  return (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">' +
    '<clipPath id="tile"><rect x="100" y="100" width="824" height="824" rx="185"/></clipPath>' +
    '<image x="100" y="100" width="824" height="824" clip-path="url(#tile)" href="data:image/png;base64,' +
    png +
    '"/>' +
    overlay +
    '</svg>'
  )
}

// node packs/load.mjs <id> <field>, for shell scripts. An absent field prints an empty line.
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href)
  console.log((await loadPack(process.argv[2]))[process.argv[3]] ?? '')
