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
    const item = {host, button, list, style}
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

  function click(e, item) {
    if (!e.isTrusted || item.busy || item.saved) return
    item.list.replaceChildren?.()
    if (item.url) return take(item, item.url)
    const found = manifests()
    // one blob player and one playlist can only belong together; anything else is asked
    const blobs = [...items.values()].filter(i => i.blob).length
    if (found.length === 1 && blobs === 1) return take(item, found[0])
    if (!found.length) return finish(item, 'Không thấy tệp tải được', true)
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
      const url = locked ? null : parse(src, /\.(mp4|webm|m3u8|mpd)$/i)
      // the script is on every page: show a button only where there is something to save
      item.host.hidden = off || small || !(url || (blob && (listed ??= manifests()).length))
      if (item.src === src && item.protected === locked) continue
      item.src = src
      item.protected = locked
      item.blob = blob
      item.url = url
      item.id = newId()
      item.busy = item.saved = false
      item.list.replaceChildren?.()
      item.button.disabled = !item.url && !item.blob
      item.button.textContent = locked ? 'Nội dung được bảo vệ'
        : item.url || item.blob ? label : 'Không hỗ trợ'
    }
  }
  setInterval(update, 800)
  update()
})()
