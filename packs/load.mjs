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
  const { productName, identifier, icon } = JSON.parse(text)
  // Both values reach shell paths, XML and replacement strings.
  if (!/^[A-Za-z][A-Za-z0-9 -]{0,30}$/.test(productName)) throw Error('Invalid productName in ' + id)
  if (!/^[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+$/.test(identifier)) throw Error('Invalid identifier in ' + id)
  return { id, productName, identifier, icon: icon ? fileURLToPath(new URL(icon, dir)) : null }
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

// node packs/load.mjs <id> <field>, for shell scripts.
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href)
  console.log((await loadPack(process.argv[2]))[process.argv[3]])
