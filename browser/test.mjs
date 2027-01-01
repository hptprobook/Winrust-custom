// Node-only tests with fake extension APIs. No browser, network, clipboard or registry access.
import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {createHash, webcrypto} from 'node:crypto'
import {createContext, runInContext, runInNewContext, Script} from 'node:vm'
const read = name => readFileSync(new URL(name, import.meta.url), 'utf8')
const manifest = JSON.parse(read('extension/manifest.json'))
const native = JSON.parse(read('native.json'))
const id = createHash('sha256').update(Buffer.from(manifest.key, 'base64')).digest('hex').slice(0, 32)
  .replace(/./g, d => String.fromCharCode(97 + parseInt(d, 16)))
const tick = () => new Promise(resolve => setTimeout(resolve, 5))

test('pinned identity, optional access and exact host registration', () => {
  assert.equal(manifest.manifest_version, 3)
  assert.equal(manifest.incognito, 'not_allowed')
  assert.deepEqual(manifest.permissions, ['activeTab', 'scripting', 'nativeMessaging', 'storage', 'contextMenus'])
  assert.deepEqual(manifest.optional_permissions, ['downloads', 'webRequest'])
  assert.deepEqual(manifest.optional_host_permissions, ['https://*/*', 'http://*/*'])
  assert.equal(manifest.host_permissions, undefined)
  assert.equal(manifest.content_scripts, undefined)
  assert.deepEqual(native.allowed_origins, ['chrome-extension://' + id + '/'])
  assert.equal(native.path, 'WinAprilNative.exe')
  const installer = read('../installer/WinApril.iss')
  assert.ok(installer.includes('AppVersion "' + manifest.version) || installer.includes('AppVersion=' + manifest.version))
  for (const vendor of ['Google\\Chrome', 'Microsoft\\Edge']) {
    const line = installer.split('\n').find(l => l.includes(vendor + '\\NativeMessagingHosts\\' + native.name))
    assert.match(line, /HKCU;.*uninsdeletekey; Tasks: bridge; Check: not InAppUpdate/)
  }
  assert.match(installer, /Name: "bridge".*unchecked/)
  for (const name of ['rules', 'worker', 'popup', 'options', 'players']) new Script(read(`extension/${name}.js`))
})

test('the dangerous types are the same in the extension and the app', () => {
  const rust = read('../host/src/downloads/names.rs').match(/DANGEROUS[^=]*=\s*&?\[([^\]]*)\]/)[1]
  const js = read('extension/rules.js').match(/DANGEROUS = \[([^\]]*)\]/)[1]
  const list = text => [...text.matchAll(/["']([a-z0-9-]+)["']/g)].map(m => m[1]).sort()
  assert.deepEqual(list(js), list(rust))
})

/** rules.js and worker.js against a fake browser and a fake host. */
function harness({answers = {}, takeover = true, storage = {}} = {}) {
  const events = {}
  const event = name => ({addListener: f => { events[name] = f }})
  const store = {settings: {takeover}, ...storage}
  const log = []
  const downloads = new Map()
  const granted = new Set(['https://site.test/*'])
  const chrome = {
    i18n: {getUILanguage: () => 'en'},
    runtime: {
      id, getManifest: () => manifest, onMessage: event('message'), onInstalled: event('installed'), onStartup: event('startup'),
      async sendNativeMessage(host, message) {
        assert.equal(host, native.name)
        log.push(message.op)
        for (const key of Object.keys(message)) assert.ok(['v', 'op', 'id', 'url', 'name', 'mime', 'size', 'items', 'quality', 'qualities', 'browser', 'extension'].includes(key), key)
        const answer = answers[message.op] ?? ({prepare: {ok: true, state: 'held'}, commit: {ok: true, state: 'queued'}, abort: {ok: true, state: 'missing'}}[message.op] || {ok: true})
        const value = typeof answer === 'function' ? await answer(message) : answer
        return {id: message.id ?? '', ...value}
      }
    },
    storage: {local: {
      async get(key) { return key === null ? structuredClone(store) : key in store ? {[key]: structuredClone(store[key])} : {} },
      async set(change) {
        assert.ok(!JSON.stringify(Object.entries(change).filter(([k]) => k.startsWith('j:'))).includes('http'), 'journal holds a link')
        Object.assign(store, structuredClone(change))
      },
      async remove(key) { delete store[key] }
    }},
    downloads: {
      onDeterminingFilename: event('determining'),
      async search({id}) { return downloads.has(id) ? [{...downloads.get(id)}] : [] },
      async pause(id) { log.push('pause'); downloads.get(id).paused = true },
      async resume(id) { log.push('resume'); downloads.get(id).paused = false },
      async cancel(id) { log.push('cancel'); Object.assign(downloads.get(id), {state: 'interrupted', error: 'USER_CANCELED', paused: false}) },
      async download({url}) { log.push('restart ' + url) }
    },
    webRequest: {onBeforeRequest: event('request')},
    contextMenus: {onClicked: event('menu'), async removeAll() {}, create: o => { log.push('menu ' + o.contexts.join()) }},
    permissions: {contains: async ({origins}) => origins.every(o => granted.has(o)), onAdded: event('added'), onRemoved: event('removed')},
    scripting: {async unregisterContentScripts() {}, async registerContentScripts(s) { log.push('players ' + s[0].matches.join()) }},
    action: {async setBadgeText() {}}
  }
  const context = createContext({chrome, URL, crypto: webcrypto, setTimeout, clearTimeout, importScripts() {}, navigator: {userAgent: 'x Edg/1'}})
  runInContext(read('extension/rules.js'), context)
  runInContext(read('extension/worker.js'), context)
  const item = (over = {}) => {
    const d = {id: 7, state: 'in_progress', paused: false, incognito: false, danger: 'safe', url: 'https://site.test/a.zip?k=1', finalUrl: 'https://cdn.test/a.zip?k=1', filename: 'a.zip', mime: 'application/zip', totalBytes: 3, ...over}
    downloads.set(d.id, d)
    return d
  }
  /** Runs the filename event to its one suggest() call. */
  const determine = async (d, method = 'GET') => {
    if (method) events.request({requestId: 'r' + d.id, url: d.finalUrl, method})
    let suggested = 0
    await new Promise(resolve => { assert.equal(events.determining({...d}, () => { suggested++; resolve() }), true) })
    await tick()
    assert.equal(suggested, 1)
  }
  return {chrome, context, events, store, log, downloads, granted, item, determine, journal: () => Object.keys(store).filter(k => k.startsWith('j:'))}
}
const steps = log => log.filter(x => !['ping'].includes(x))

test('a public GET download of any size is cancelled only after WinApril holds it', async () => {
  const h = harness()
  const d = h.item({totalBytes: 1})
  await h.determine(d)
  assert.deepEqual(steps(h.log), ['pause', 'prepare', 'cancel', 'commit'])
  assert.equal(h.journal().length, 0)
})

test('everything else stays with the browser', async () => {
  const cases = [
    [{incognito: true}], [{byExtensionId: 'x'}], [{danger: 'file'}], [{paused: true}], [{state: 'complete'}],
    [{finalUrl: 'blob:https://site.test/1'}], [{url: 'data:text/plain,1'}], [{finalUrl: 'https://u:p@site.test/a.zip'}],
    [{filename: 'setup.exe'}], [{finalUrl: 'https://cdn.test/tool.msi'}], [{mime: 'text/html'}], [{finalUrl: 'https://cdn.test/v.m3u8'}],
    [{}, 'POST'], [{}, null]
  ]
  for (const [over, method = 'GET'] of cases) {
    const h = harness()
    await h.determine(h.item(over), method)
    assert.deepEqual(steps(h.log), [], JSON.stringify([over, method]))
  }
  const off = harness({takeover: false})
  await off.determine(off.item())
  assert.deepEqual(steps(off.log), [])
  const bypass = harness({storage: {bypassUntil: Date.now() + 5000}})
  await bypass.determine(bypass.item())
  assert.deepEqual(steps(bypass.log), [])
  assert.equal(bypass.store.bypassUntil, undefined)
  // a form post that redirects to a GET is still a post
  const posted = harness()
  const d = posted.item()
  posted.events.request({requestId: 'p', url: 'https://site.test/form', method: 'POST'})
  posted.events.request({requestId: 'p', url: d.finalUrl, method: 'GET'})
  await posted.determine(d, null)
  assert.deepEqual(steps(posted.log), [])
})

test('site and type choices', () => {
  const h = harness()
  const keeps = runInContext('keeps', h.context)
  const choice = {takeover: true, scope: 'selected', sites: ['site.test'], excludeSites: ['bad.test'], excludeTypes: ['iso']}
  const d = over => h.item(over)
  assert.equal(keeps(d({referrer: 'https://www.site.test/p'}), choice, 'GET'), '')
  assert.equal(keeps(d({url: 'https://other.test/a.zip', finalUrl: 'https://other.test/a.zip'}), choice, 'GET'), 'site')
  assert.equal(keeps(d({referrer: 'https://x.bad.test/'}), choice, 'GET'), 'excluded')
  assert.equal(keeps(d({filename: 'disk.ISO'}), choice, 'GET'), 'excluded')
  assert.deepEqual([...runInContext('sites', h.context)('https://A.test/x *.b.test\nbad')], ['a.test', 'b.test'])
  assert.deepEqual([...runInContext('types', h.context)('.PDF, *.jpg ../x')], ['pdf', 'jpg'])
})

test('a refusal, a lost answer and a manual choice give the download back', async () => {
  for (const answer of [{ok: false, error: 'auth'}, {ok: false, error: 'app'}, () => { throw Error('Native host has exited.') }]) {
    const h = harness({answers: {prepare: answer}})
    await h.determine(h.item())
    assert.deepEqual(steps(h.log), ['pause', 'prepare', 'abort', 'resume'])
    assert.equal(h.downloads.get(7).state, 'in_progress')
    assert.equal(h.journal().length, 0)
  }
  // the user cancels while WinApril is asked: nothing is committed or restarted
  const h = harness({answers: {prepare: () => { h.downloads.get(7).state = 'interrupted'; return {ok: true, state: 'held'} }}})
  await h.determine(h.item())
  assert.deepEqual(steps(h.log), ['pause', 'prepare', 'abort'])
  // the user pressed Download in WinApril before the abort
  const taken = harness({answers: {prepare: {ok: false, error: 'timeout'}, abort: {ok: false, error: 'started'}}})
  await taken.determine(taken.item())
  assert.deepEqual(steps(taken.log), ['pause', 'prepare', 'abort', 'cancel'])
})

test('lost acknowledgments and worker restarts neither lose nor double a file', async () => {
  const silent = () => { throw Error('Native host has exited.') }
  const first = harness({answers: {commit: silent}})
  await first.determine(first.item())
  assert.deepEqual(steps(first.log), ['pause', 'prepare', 'cancel', 'commit', 'commit', 'commit'])
  assert.equal(first.journal().length, 1)
  const key = first.journal()[0]
  assert.equal(first.store[key].state, 'committing')
  // the next worker finishes it
  const next = harness({storage: {[key]: first.store[key]}})
  await tick()
  assert.deepEqual(steps(next.log), ['commit'])
  assert.equal(next.journal().length, 0)
  // stopped between pause and answer
  const early = harness({storage: {'j:a': {downloadId: 7, state: 'preparing'}}})
  await tick()
  assert.deepEqual(steps(early.log), ['abort'])
  // WinApril no longer has the job: the browser downloads it again
  const gone = harness({answers: {commit: {ok: false, error: 'missing'}}})
  await gone.determine(gone.item())
  assert.ok(gone.log.includes('restart https://cdn.test/a.zip?k=1'))
  assert.equal(gone.journal().length, 0)
  // cancelled in WinApril by the user: respected
  const no = harness({answers: {commit: {ok: false, error: 'cancelled'}}})
  await no.determine(no.item())
  assert.ok(!no.log.some(x => x.startsWith('restart')))
})

test('the context menu, page messages and player sites', async () => {
  let sent
  const h = harness({answers: {add: m => { sent = m; return {ok: true} }, probe: {ok: true, qualities: ['720p', '360p']}}, storage: {playerSites: ['https://site.test/*', 'https://revoked.test/*']}})
  await h.events.installed()
  assert.ok(h.log.includes('menu link,video,audio,image'))
  assert.ok(h.log.includes('players https://site.test/*'))
  await h.events.menu({menuItemId: 'winapril', linkUrl: 'https://files.test/x.zip'}, {id: 1})
  assert.equal(sent.url, 'https://files.test/x.zip')
  assert.match(sent.id, /^[0-9a-f]{32}$/)
  sent = undefined
  await h.events.menu({menuItemId: 'winapril', linkUrl: 'file:///c:/x'}, {id: 1})
  await h.events.menu({menuItemId: 'winapril', linkUrl: 'https://files.test/x.zip'}, {id: 1, incognito: true})
  assert.equal(sent, undefined)
  const send = (msg, sender) => new Promise(resolve => { if (!h.events.message(msg, sender, resolve)) resolve(false) })
  const frame = {id, tab: {id: 3}, frameId: 2, url: 'https://site.test/embed'}
  const msg = {type: 'save', id: 'a'.repeat(32), url: 'https://video.test/m.webm'}
  assert.equal((await send(msg, frame)).ok, true)
  assert.equal((await send({...msg, type: 'probe', url: 'https://video.test/m.mpd'}, frame)).qualities.length, 2)
  await send({...msg, url: 'https://video.test/m.m3u8', quality: '360p', qualities: ['720p', '360p']}, frame)
  assert.equal(sent.quality, '360p')
  sent = undefined
  for (const [m, s] of [[msg, {...frame, url: 'https://revoked.test/'}], [msg, {...frame, url: 'https://other.test/'}], [msg, {...frame, id: 'x'}],
    [{...msg, url: 'https://video.test/v.exe'}, frame], [{...msg, url: 'blob:https://site.test/1'}, frame], [{...msg, id: 'short'}, frame], [{type: 'sync'}, frame]]) {
    const reply = await send(m, s)
    assert.ok(!reply || !reply.ok, JSON.stringify([m, s]))
  }
  assert.equal(sent, undefined)
})

/** players.js against a fake page. */
function page(videos, resources, answer) {
  const sent = [], boxes = []
  const element = tag => {
    const e = {tag, style: {}, children: [], textContent: '', append(...c) { e.children.push(...c) }, replaceChildren() { e.children = [] }, remove() {},
      attachShadow() { return {append: (button, list) => boxes.push({button, list})} }}
    return e
  }
  const document = {querySelectorAll: () => videos, documentElement: {append() {}}, createElement: element}
  const chrome = {i18n: {getUILanguage: () => 'vi'}, runtime: {onMessage: {addListener() {}}, sendMessage: async m => { sent.push(m); return answer(m, sent) }}}
  const performance = {getEntriesByType: () => resources.map(name => ({name}))}
  runInNewContext(read('extension/players.js'), {chrome, document, performance, innerHeight: 900, setInterval() {}, URL, crypto: webcrypto, confirm: () => true})
  return {sent, boxes, press: async b => { await b.onclick({isTrusted: true}); await tick() }}
}
const video = (currentSrc, extra = {}) => ({currentSrc, isConnected: true, mediaKeys: null, getBoundingClientRect: () => ({width: 320, height: 180, top: 0, left: 0, bottom: 180}), ...extra})

test('players are independent, retries reuse the ID and protected players stay disabled', async () => {
  const p = page([video('https://site.test/1.mp4'), video('https://site.test/2.webm'), video('https://site.test/3.webm', {mediaKeys: {}})], [], (m, sent) => ({ok: sent.length > 1}))
  assert.equal(p.boxes.length, 3)
  assert.equal(p.boxes[2].button.disabled, true)
  await p.boxes[0].button.onclick({isTrusted: false})
  assert.equal(p.sent.length, 0)
  for (const i of [0, 0, 0, 1, 2]) await p.press(p.boxes[i].button)
  assert.equal(p.sent.length, 3)
  assert.equal(p.sent[0].id, p.sent[1].id)
  assert.notEqual(p.sent[1].id, p.sent[2].id)
})

test('playlists: qualities are chosen, ambiguity is asked, protection is shown', async () => {
  const answer = m => m.type === 'probe' ? {ok: true, qualities: ['720p', '360p']} : {ok: true}
  const one = page([video('blob:https://site.test/x')], ['https://site.test/master.m3u8', 'https://site.test/seg1.ts'], answer)
  await one.press(one.boxes[0].button)
  assert.deepEqual(one.boxes[0].list.children.map(b => b.textContent), ['720p', '360p'])
  await one.press(one.boxes[0].list.children[1])
  assert.equal(one.sent[1].quality, '360p')
  assert.equal(one.sent[1].url, 'https://site.test/master.m3u8')
  const two = page([video('blob:https://site.test/x')], ['https://site.test/a.m3u8', 'https://site.test/b.mpd'], answer)
  await two.press(two.boxes[0].button)
  assert.equal(two.sent.length, 0)
  assert.equal(two.boxes[0].list.children.length, 2)
  const locked = page([video('https://site.test/a.mpd')], [], () => ({ok: false, error: 'protected'}))
  await locked.press(locked.boxes[0].button)
  assert.equal(locked.boxes[0].button.disabled, true)
  assert.match(locked.boxes[0].button.textContent, /bảo vệ/)
})
