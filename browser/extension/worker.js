importScripts('rules.js')

// --- failures the popup shows: a code and a file name, never a link
async function note(code, name) {
  const {recent = []} = await chrome.storage.local.get('recent')
  await chrome.storage.local.set({recent: [{at: Date.now(), code, name: baseName(name).slice(0, 80)}, ...recent].slice(0, 5)})
}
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

async function takeover(download) {
  const choice = await settings()
  const url = download.finalUrl || download.url
  if (keeps(download, choice, methods.get(url))) return
  const {bypassUntil = 0} = await chrome.storage.local.get('bypassUntil')
  if (bypassUntil > Date.now()) return chrome.storage.local.remove('bypassUntil')
  const id = newId(), name = baseName(download.filename) || urlName(link(url))
  let entry = {downloadId: download.id, state: 'preparing'}
  active.add(id)
  try {
    await journal(id, entry)
    await chrome.downloads.pause(download.id)
    const size = download.totalBytes > 0 ? download.totalBytes : -1
    const reply = await native({v: 2, op: 'prepare', id, url, name: name.slice(0, 255), mime: (download.mime || '').slice(0, 200), size})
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

// The two optional permissions: their events exist only after the user has allowed them.
const listening = new Set()
function listen() {
  if (chrome.webRequest && !listening.has('web')) {
    listening.add('web')
    chrome.webRequest.onBeforeRequest.addListener(seen, {urls: ['http://*/*', 'https://*/*']})
  }
  if (chrome.downloads && !listening.has('downloads')) {
    listening.add('downloads')
    chrome.downloads.onDeterminingFilename.addListener(determining)
  }
}

// --- video buttons: only on sites the user enabled, in their permitted frames
async function syncPlayers() {
  const {playerSites = []} = await chrome.storage.local.get('playerSites')
  const matches = []
  for (const origin of playerSites) if (await chrome.permissions.contains({origins: [origin]})) matches.push(origin)
  await chrome.scripting.unregisterContentScripts().catch(() => {})
  if (matches.length) await chrome.scripting.registerContentScripts([{id: 'players', js: ['players.js'], matches, allFrames: true, runAt: 'document_idle'}])
}

async function fromPage(msg, sender) {
  const page = link(sender.url)
  const {playerSites = []} = await chrome.storage.local.get('playerSites')
  const origin = page && page.protocol + '//' + page.hostname + '/*'
  if (!page || !playerSites.includes(origin) || !await chrome.permissions.contains({origins: [origin]})) return {ok: false, error: 'invalid'}
  const url = link(msg.url)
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
  if (sender.id !== chrome.runtime.id) return false
  if (msg?.type === 'sync') {
    // only this extension's own pages, never a content script
    if (sender.tab && !sender.url?.startsWith('chrome-extension://')) return false
    listen()
    syncPlayers().then(() => reply(true), () => reply(false))
    return true
  }
  if (!sender.tab || sender.tab.incognito) return false
  fromPage(msg, sender).then(reply, () => reply({ok: false}))
  return true
})

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId !== 'winapril' || tab?.incognito) return
  const url = link(info.linkUrl || info.srcUrl)
  const reply = url ? await native({v: 2, op: 'add', id: newId(), url: url.href}) : {ok: false, error: 'type'}
  if (!reply.ok) await note(reply.error, url ? urlName(url) : '')
  await badge(reply.ok, tab?.id)
})
chrome.runtime.onInstalled.addListener(async () => {
  await chrome.contextMenus.removeAll()
  chrome.contextMenus.create({id: 'winapril', title: t('Tải bằng WinApril', 'Download with WinApril'), contexts: ['link', 'video', 'audio', 'image']})
  await syncPlayers()
  await ping()
})
chrome.runtime.onStartup.addListener(() => { ping(); reconcile() })
chrome.permissions.onAdded.addListener(listen)
chrome.permissions.onRemoved.addListener(() => {
  // an event taken away is gone with its listeners
  listening.clear()
  listen()
  syncPlayers()
})

listen()
reconcile()
