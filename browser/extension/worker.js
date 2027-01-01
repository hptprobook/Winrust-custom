importScripts('rules.js')

// --- why the browser kept the last download: a code and a file name, never a link
const note = (code, name) => chrome.storage.local.set({last: {at: Date.now(), code, name: baseName(name).slice(0, 80)}})
async function badge(ok, tabId) {
  await chrome.action.setBadgeText({text: ok ? '✓' : '!', tabId})
  setTimeout(() => chrome.action.setBadgeText({text: '', tabId}).catch(() => {}), 4000)
}

// --- which request method led to a link (memory only)
const methods = new Map(), posted = new Set()
function seen(details) {
  if (details.method !== 'GET') posted.add(details.requestId)
  methods.set(details.url, posted.has(details.requestId) ? 'POST' : 'GET')
  if (methods.size > 500) methods.delete(methods.keys().next().value)
  if (posted.size > 500) posted.delete(posted.values().next().value)
}

// --- the handoff journal: 'j:<id>' = {downloadId, state}. It holds no link.
const active = new Set()
const journal = (id, entry) => chrome.storage.local.set({['j:' + id]: entry})
const forget = id => chrome.storage.local.remove('j:' + id)
const item = async id => (await chrome.downloads.search({id}))[0]
const ourCancel = d => d?.state === 'interrupted' && d.error === 'USER_CANCELED'
const resume = async id => {
  const d = await item(id)
  if (d?.state === 'in_progress' && d.paused) await chrome.downloads.resume(id).catch(() => {})
}

/** Take the held job out of WinApril, then let the browser carry on. */
async function giveBack(id, entry) {
  const reply = await native({v: 2, op: 'abort', id})
  if (reply.ok) {
    await resume(entry.downloadId)
    return forget(id)
  }
  // someone pressed Download in WinApril: the browser's copy would be a second one
  if (reply.error === 'started') {
    await chrome.downloads.cancel(entry.downloadId).catch(() => {})
    return forget(id)
  }
  // no answer: a held job never starts by itself, so the browser may continue; abort again later
  await resume(entry.downloadId)
  await journal(id, {...entry, state: 'aborting'})
}

/** The browser's download is cancelled: WinApril has to take it, or the browser has to restart it. */
async function commit(id, entry) {
  let reply
  for (let i = 0; i < 3; i++) {
    reply = await native({v: 2, op: 'commit', id})
    if (reply.ok || reply.error === 'missing' || reply.error === 'cancelled') break
  }
  if (reply.ok) return forget(id)
  if (reply.error === 'cancelled') return forget(id)
  if (reply.error === 'missing') {
    const d = await item(entry.downloadId)
    // started by this extension, so it is not taken over a second time
    if (d) await chrome.downloads.download({url: d.finalUrl || d.url})
    await note('no_answer', d?.filename)
    return forget(id)
  }
  // the held job waits in WinApril; try again at the next start of this worker
  await note(reply.error)
}

async function settle(id, entry) {
  if (entry.state === 'committing') return commit(id, entry)
  if (entry.state === 'cancelling') {
    const d = await item(entry.downloadId)
    if (!d || ourCancel(d)) {
      await journal(id, {...entry, state: 'committing'})
      return commit(id, entry)
    }
  }
  return giveBack(id, entry)
}

async function reconcile() {
  if (!chrome.downloads) return
  const all = await chrome.storage.local.get(null)
  for (const [key, entry] of Object.entries(all)) {
    const id = key.slice(2)
    if (!key.startsWith('j:') || active.has(id)) continue
    active.add(id)
    await settle(id, entry).catch(() => {})
    active.delete(id)
  }
}

// --- sign-in downloads: the cookies go along only after a fetch without them was refused
const SIGNIN = ['auth', 'html', 'size', 'gone', 'server']
async function session(url, referrer, signedIn = true) {
  const jar = new Map()
  // the second list holds partitioned cookies; older browsers refuse the argument
  for (const query of signedIn ? [{url}, {url, partitionKey: {topLevelSite: new URL(url).origin}}] : []) {
    let found = []
    try { found = await chrome.cookies.getAll(query) } catch {}
    for (const c of found) jar.set(c.name + '\n' + c.path, c.name ? c.name + '=' + c.value : c.value)
  }
  const plain = text => /^[ -~]*$/.test(text)
  const out = {cookie: [...jar.values()].filter(plain).join('; '), referrer: link(referrer)?.href || '', agent: globalThis.navigator?.userAgent || ''}
  for (const [key, max] of [['cookie', 32768], ['referrer', 8192], ['agent', 512]]) if (!out[key] || out[key].length > max || !plain(out[key])) delete out[key]
  return out
}
async function prepare(message, referrer) {
  const reply = await native(message)
  if (reply.ok || !SIGNIN.includes(reply.error)) return reply
  return native({...message, ...await session(message.url, referrer)})
}

// --- a video page goes to yt-dlp. The app keeps the sign-in sealed and uses it only if the site asks.
async function video(url, referrer, {id = newId(), name = '', quality = ''} = {}) {
  const message = {v: 2, op: 'video', id, url: url.href, ...await session(url.href, referrer, !privateSite(url))}
  if (name) message.name = name.slice(0, 200)
  if (quality) message.quality = quality
  return native(message)
}

async function takeover(download) {
  const choice = await settings()
  const url = download.finalUrl || download.url
  const name = baseName(download.filename) || (link(url) ? urlName(link(url)) : '')
  const kept = keeps(download, choice, methods.get(url))
  if (kept) {
    if (!['off', 'extension', 'state', 'incognito'].includes(kept)) await note(kept, name)
    return
  }
  const {bypassUntil = 0} = await chrome.storage.local.get('bypassUntil')
  if (bypassUntil > Date.now()) return chrome.storage.local.remove('bypassUntil')
  const id = newId()
  let entry = {downloadId: download.id, state: 'preparing'}
  active.add(id)
  try {
    await journal(id, entry)
    await chrome.downloads.pause(download.id)
    const size = download.totalBytes > 0 ? download.totalBytes : -1
    const reply = await prepare({v: 2, op: 'prepare', id, url, name: name.slice(0, 255), mime: (download.mime || '').slice(0, 200), size}, download.referrer)
    if (!reply.ok || reply.state !== 'held') {
      if (reply.error !== 'duplicate') await note(reply.error, name)
      return await giveBack(id, entry)
    }
    const now = await item(download.id)
    // the user resumed or cancelled it while we asked: their choice wins
    if (!now || now.state !== 'in_progress' || !now.paused) return await giveBack(id, entry)
    await journal(id, entry = {...entry, state: 'cancelling'})
    await chrome.downloads.cancel(download.id)
    if (!ourCancel(await item(download.id))) return await giveBack(id, entry)
    await journal(id, entry = {...entry, state: 'committing'})
    await chrome.storage.local.remove('last')
    await commit(id, entry)
  } catch {
    await settle(id, entry).catch(() => {})
  } finally { active.delete(id) }
}

// The browser waits for suggest() before it finishes a download, however small it is.
function determining(download, suggest) {
  takeover(download).catch(() => {}).finally(() => { try { suggest() } catch {} })
  return true
}

// Listeners are added at the top level, so that an event can start a sleeping worker.
chrome.webRequest.onBeforeRequest.addListener(seen, {urls: ['http://*/*', 'https://*/*']})
chrome.downloads.onDeterminingFilename.addListener(determining)

// --- video buttons: on every site, except the ones turned off in the popup
const siteOf = u => u.hostname.split('.').slice(-2).join('.')
async function fromPage(msg, sender) {
  const page = link(sender.tab.url || sender.url)
  const {playerOff = []} = await chrome.storage.local.get('playerOff')
  if (!page || !link(sender.url) || playerOff.includes(page.hostname)) return {ok: false, error: 'invalid'}
  const url = link(msg.url)
  if (msg.type === 'video') {
    // a player may only ask for its own site, or a known video site
    if (!url || !(platform(url) || siteOf(url) === siteOf(link(sender.url)))) return {ok: false, error: 'type'}
    if (!/^[0-9a-f]{32}$/.test(msg.id) || !QUALITIES.includes(msg.quality)) return {ok: false, error: 'invalid'}
    const reply = await video(url, page.href, {id: msg.id, quality: msg.quality, name: String(msg.name || '')})
    return {ok: reply.ok, error: reply.error}
  }
  if (!url || !MEDIA.includes(typeOf(url.pathname))) return {ok: false, error: 'type'}
  if (msg.type === 'probe') {
    const reply = await native({v: 2, op: 'probe', url: url.href})
    return {ok: reply.ok, error: reply.error, qualities: reply.qualities}
  }
  if (msg.type !== 'save' || !/^[0-9a-f]{32}$/.test(msg.id)) return {ok: false, error: 'invalid'}
  const message = {v: 2, op: 'add', id: msg.id, url: url.href}
  if (typeof msg.quality === 'string' && Array.isArray(msg.qualities)) Object.assign(message, {quality: msg.quality, qualities: msg.qualities})
  const reply = await native(message)
  return {ok: reply.ok, error: reply.error}
}

chrome.runtime.onMessage.addListener((msg, sender, reply) => {
  if (sender.id !== chrome.runtime.id || !sender.tab || sender.tab.incognito) return false
  fromPage(msg, sender).then(reply, () => reply({ok: false}))
  return true
})

// --- right click: the same check as a takeover, so a sign-in file works here too
async function save(url, referrer) {
  if (platform(url)) return video(url, referrer)
  const id = newId()
  const add = () => native({v: 2, op: 'add', id, url: url.href})
  if (['m3u8', 'mpd'].includes(typeOf(url.pathname))) return add()
  const reply = await prepare({v: 2, op: 'prepare', id, url: url.href}, referrer)
  // a page instead of a file: there may be a video on it
  if (reply.error === 'html') return video(url, referrer)
  return reply.ok ? native({v: 2, op: 'commit', id}) : reply
}
chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId !== 'winapril' || tab?.incognito) return
  // a player that only has a blob: address stands for its page
  const url = link(info.linkUrl || info.srcUrl) || (info.mediaType === 'video' ? link(info.frameUrl || info.pageUrl) : null)
  const reply = url ? await save(url, info.pageUrl) : {ok: false, error: 'type'}
  if (!reply.ok) await note(reply.error, url ? urlName(url) : '')
  await badge(reply.ok, tab?.id)
})
chrome.runtime.onInstalled.addListener(async details => {
  await chrome.contextMenus.removeAll()
  chrome.contextMenus.create({id: 'winapril', title: 'Tải bằng WinApril', contexts: ['link', 'video', 'audio', 'image']})
  // before 0.9.0 taking over was off until allowed, and saving the settings stored that "off"
  if (details?.reason === 'update' && /^0\.[0-8]\./.test(details.previousVersion)) {
    await chrome.storage.local.set({settings: {...await settings(), takeover: true}})
    await chrome.storage.local.remove(['recent', 'playerSites'])
    await chrome.scripting.unregisterContentScripts().catch(() => {})
  }
  await ping()
})
chrome.runtime.onStartup.addListener(() => { ping(); reconcile() })
reconcile()
