;(() => {
  if (globalThis.winAprilActive) return
  globalThis.winAprilActive = true
  // the site in the address bar, also inside a frame from elsewhere
  let site = ''
  try { site = new URL(location.ancestorOrigins?.[location.ancestorOrigins.length - 1] || location.href).hostname } catch {}
  let off = false
  const turned = list => { off = (list || []).includes(site) }
  chrome.storage.local.get('playerOff').then(v => turned(v.playerOff))
  chrome.storage.onChanged.addListener(changes => { if (changes.playerOff) turned(changes.playerOff.newValue) })
  const items = new Map()
  const newId = () => Array.from(crypto.getRandomValues(new Uint8Array(16)), b => b.toString(16).padStart(2, '0')).join('')
  const parse = (src, kinds) => {
    try {
      const u = new URL(src)
      return /^https?:$/.test(u.protocol) && !u.username && !u.password && kinds.test(u.pathname) ? u.href : null
    } catch { return null }
  }
  const label = 'Tải bằng WinApril'
  const QUALITIES = [['best', 'Tốt nhất'], ['1080', '1080p'], ['720', '720p'], ['mp3', 'Chỉ âm thanh MP3']]
  // video sites, and what the address of one video looks like there
  const SITES = {
    'youtube.com': /^\/(watch\?v=|shorts\/|embed\/|clip\/)[\w-]/, 'youtu.be': /^\/[\w-]+/,
    'tiktok.com': /\/video\/\d+|^\/t\/\w+/, 'facebook.com': /\/videos\/|^\/reel\/\d+|^\/watch\/?\?v=\d|^\/share\/[vr]\//,
    'fb.watch': /^\/[\w-]+/, 'instagram.com': /\/(reel|reels|p|tv)\/[\w-]+/, 'x.com': /\/status\/\d+/, 'twitter.com': /\/status\/\d+/,
    'vimeo.com': /\/\d{5,}/, 'dailymotion.com': /^\/(embed\/)?video\//, 'dai.ly': /^\/\w+/, 'twitch.tv': /\/videos\/\d+|\/clip\//,
    'reddit.com': /\/comments\//, 'soundcloud.com': /^\/[\w-]+\/[\w-]+/, 'bilibili.com': /\/video\//, 'b23.tv': /^\/\w+/
  }
  const siteOf = host => Object.keys(SITES).find(s => host === s || host.endsWith('.' + s))
  let here = ''
  try { here = siteOf(new URL(location.href).hostname) || '' } catch {}

  /** The address of one video, without tracking; null for anything else. */
  function single(text) {
    if (!text) return null
    try {
      const u = new URL(text, location.href)
      const site = siteOf(u.hostname)
      if (!site || !/^https?:$/.test(u.protocol) || u.username || u.password) return null
      const v = u.searchParams.get('v')
      u.search = v ? '?v=' + v : ''
      u.hash = ''
      return SITES[site].test(u.pathname + u.search) ? u.href : null
    } catch { return null }
  }
  /** Which video a player on a video site shows; null when a list does not tell. */
  function permalink(video) {
    const own = single(video.closest?.('a[href]')?.href) || single(location.href)
    if (own) return own
    // the nearest box around this one player that names exactly one video
    for (let e = video.parentElement, depth = 0; e && depth < 12; e = e.parentElement, depth++) {
      if (e.querySelectorAll('video').length > 1) break
      const found = new Set([...e.querySelectorAll('a[href]')].map(a => single(a.href)).filter(Boolean))
      if (found.size) return found.size === 1 ? [...found][0] : null
    }
    return null
  }
  const short = url => { const u = new URL(url); return u.hostname + ' · ' + u.pathname.split('/').pop().slice(0, 40) }

  /** Playlists this frame has loaded, for a player whose own address is only a blob. */
  const manifests = () => [...new Set(performance.getEntriesByType('resource')
    .map(e => parse(e.name, /\.(m3u8|mpd)$/i)).filter(Boolean))].slice(-8)

  function attach(video) {
    const host = document.createElement('div')
    host.style.cssText = 'position:fixed;z-index:2147483646'
    const shadow = host.attachShadow({mode: 'closed'})
    const style = 'display:block;font:600 14px system-ui;color:white;background:#164992;border:1px solid white;border-radius:7px;padding:8px 12px;cursor:pointer;margin-bottom:4px;text-align:left;max-width:320px'
    const button = document.createElement('button')
    button.style.cssText = style
    const list = document.createElement('div')
    shadow.append(button, list)
    document.documentElement.append(host)
    const item = {host, button, list, style, video}
    items.set(video, item)
    video.addEventListener?.('encrypted', () => { item.encrypted = true })
    button.onclick = e => click(e, item)
    return item
  }

  function choose(item, options) {
    item.list.replaceChildren?.()
    for (const {text, run} of options) {
      const b = document.createElement('button')
      b.style.cssText = item.style
      b.textContent = text
      b.onclick = e => {
        if (!e.isTrusted) return
        item.list.replaceChildren?.()
        run()
      }
      item.list.append(b)
    }
  }
  const finish = (item, text, enabled) => {
    item.busy = false
    item.button.disabled = !enabled
    item.button.textContent = text
  }

  async function save(item, url, extra) {
    const id = item.id
    item.busy = item.button.disabled = true
    const reply = await chrome.runtime.sendMessage({type: 'save', id, url, ...extra}).catch(() => null)
    if (item.id !== id) return
    if (reply?.ok) {
      item.saved = true
      return finish(item, 'Đã xếp hàng trong WinApril', false)
    }
    // the same ID again, so a lost answer cannot queue it twice
    finish(item, reply?.error === 'protected' ? 'Nội dung được bảo vệ'
      : 'Chưa được · Thử lại', reply?.error !== 'protected')
  }

  async function take(item, url) {
    if (!/\.(m3u8|mpd)$/i.test(new URL(url).pathname)) return save(item, url)
    item.busy = item.button.disabled = true
    item.button.textContent = 'Đang xem chất lượng…'
    const id = item.id
    const reply = await chrome.runtime.sendMessage({type: 'probe', url}).catch(() => null)
    if (item.id !== id) return
    if (!reply?.ok) {
      return finish(item, reply?.error === 'protected' ? 'Nội dung được bảo vệ'
        : reply?.error === 'unsupported' ? 'Không hỗ trợ (trực tiếp hoặc mã hóa)'
        : 'Không đọc được · Thử lại', reply?.error !== 'protected' && reply?.error !== 'unsupported')
    }
    const qualities = reply.qualities || []
    item.busy = false
    if (qualities.length < 2) return save(item, url)
    finish(item, 'Chọn chất lượng:', true)
    choose(item, qualities.map(quality => ({text: quality, run: () => save(item, url, {quality, qualities})})))
  }

  /** yt-dlp reads the page itself: the person picks a quality first. */
  function page(item) {
    const url = here ? permalink(item.video) : location.href
    if (!url) return finish(item, 'Mở riêng video này rồi tải', true)
    finish(item, 'Chọn chất lượng:', true)
    choose(item, QUALITIES.map(([quality, text]) => ({text, run: () => {
      // another video or quality is another request
      const key = quality + ' ' + url
      if (item.key && item.key !== key) item.id = newId()
      item.key = key
      return save(item, url, {type: 'video', quality, name: document.title || ''})
    }})))
  }

  function click(e, item) {
    if (!e.isTrusted || item.busy || item.saved) return
    item.list.replaceChildren?.()
    if (item.url) return take(item, item.url)
    if (here) return page(item)
    const found = manifests()
    // one blob player and one playlist can only belong together; anything else is asked
    const blobs = [...items.values()].filter(i => i.blob).length
    if (found.length === 1 && blobs === 1) return take(item, found[0])
    if (!found.length) return page(item)
    finish(item, 'Chọn nguồn video:', true)
    choose(item, found.map(url => ({text: short(url), run: () => take(item, url)})))
  }

  function update() {
    for (const [v, item] of items) if (!v.isConnected) { item.host.remove(); items.delete(v) }
    let listed
    for (const v of document.querySelectorAll('video')) {
      const item = items.get(v) || attach(v)
      const r = v.getBoundingClientRect()
      const small = r.width < 160 || r.height < 90 || r.bottom < 30 || r.top > innerHeight
      item.host.style.top = Math.max(0, r.top + 8) + 'px'
      item.host.style.left = Math.max(0, r.left + 8) + 'px'
      const src = v.currentSrc || v.src || v.querySelector?.('source')?.src || ''
      const locked = !!v.mediaKeys || !!item.encrypted
      const blob = !locked && src.startsWith('blob:')
      const url = locked || here ? null : parse(src, /\.(mp4|webm|m3u8|mpd)$/i)
      const usable = !locked && !!(here ? src : url || blob)
      // the script is on every page: show a button only where there is something to save
      item.host.hidden = off || small || !usable
      if (item.src === src && item.protected === locked && item.at === location.href) continue
      item.at = location.href
      item.key = ''
      item.src = src
      item.protected = locked
      item.blob = blob
      item.url = url
      item.id = newId()
      item.busy = item.saved = false
      item.list.replaceChildren?.()
      item.button.disabled = !usable
      item.button.textContent = locked ? 'Nội dung được bảo vệ'
        : usable ? label : 'Không hỗ trợ'
    }
  }
  setInterval(update, 800)
  update()
})()
