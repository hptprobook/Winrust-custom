const el = id => document.getElementById(id)
function button(id, text, run) {
  const b = el(id)
  b.textContent = text
  b.hidden = false
  b.disabled = false
  b.onclick = run
}
const originOf = u => u.protocol + '//' + u.hostname + '/*'
const inPage = async (tabId, func) => (await chrome.scripting.executeScript({target: {tabId}, func}))[0]?.result || []

async function connection() {
  const reply = await ping()
  if (!reply.ok) return explain(reply.error)
  if (reply.version !== chrome.runtime.getManifest().version) return explain('version')
  return reply.app
    ? t('Đã kết nối với WinApril.', 'Connected to WinApril.')
    : t('Cầu nối tốt. WinApril đang đóng, sẽ tự mở khi có lượt tải.', 'Bridge ready. WinApril is closed and starts with a download.')
}

async function setSites(change) {
  const {playerSites = []} = await chrome.storage.local.get('playerSites')
  await chrome.storage.local.set({playerSites: change(playerSites)})
  await chrome.runtime.sendMessage({type: 'sync'})
}
async function enable(tabId, origins) {
  if (!await chrome.permissions.request({origins})) return
  await setSites(list => [...new Set([...list, ...origins])])
  await chrome.scripting.executeScript({target: {tabId, allFrames: true}, files: ['players.js']}).catch(() => {})
  window.close()
}

async function page() {
  const [tab] = await chrome.tabs.query({active: true, currentWindow: true})
  const site = link(tab?.url)
  if (!site) { el('site').textContent = t('Trang này không hỗ trợ.', 'This page is not supported.'); return }
  const origin = originOf(site)
  const {playerSites = []} = await chrome.storage.local.get('playerSites')
  const on = playerSites.includes(origin) && await chrome.permissions.contains({origins: [origin]})
  el('site').textContent = site.hostname + ' · ' + (on
    ? t('Đã bật nút tải video.', 'Video buttons are on.')
    : t('Chưa bật nút tải video.', 'Video buttons are off.'))
  button('toggle', on ? t('Tắt nút video ở trang này', 'Turn video buttons off here') : t('Bật nút video ở trang này', 'Turn video buttons on here'), async () => {
    if (!on) return enable(tab.id, [origin])
    await setSites(list => list.filter(o => o !== origin))
    await chrome.tabs.sendMessage(tab.id, {disable: true}).catch(() => {})
    window.close()
  })
  // players inside frames of other sites need those sites allowed too
  const frames = await inPage(tab.id, () => [...document.querySelectorAll('iframe[src]')].map(f => f.src)).catch(() => [])
  const others = [...new Set(frames.map(link).filter(Boolean).map(originOf))].filter(o => o !== origin && !playerSites.includes(o)).slice(0, 10)
  if (on && others.length) button('frames', t('Cho phép khung nhúng: ', 'Allow embedded frames: ') + others.map(o => new URL(o.slice(0, -1)).hostname).join(', '), () => enable(tab.id, others))
  button('collect', t('Tìm liên kết tệp trên trang', 'Find file links on this page'), async () => {
    const hrefs = await inPage(tab.id, () => [...document.querySelectorAll('a[href]')].map(a => a.href)).catch(() => [])
    const found = [...new Set(hrefs.map(link).filter(u => u && FILES.includes(typeOf(urlName(u)))).map(u => u.href))].slice(0, 100)
    el('collect').disabled = true
    if (!found.length) { el('collect').textContent = t('Không thấy liên kết tệp', 'No file links found'); return }
    button('send', t(`Gửi ${found.length} liên kết tới WinApril`, `Send ${found.length} links to WinApril`), async () => {
      el('send').disabled = true
      const reply = await native({v: 2, op: 'add', items: found.map(url => ({id: newId(), url}))})
      el('send').textContent = reply.ok
        ? t(`Đã thêm ${reply.added}, đã có ${reply.duplicate}, bỏ ${reply.rejected}`, `Added ${reply.added}, already there ${reply.duplicate}, refused ${reply.rejected}`)
        : explain(reply.error)
    })
  })
}

async function start() {
  el('options').textContent = t('Cài đặt và thêm nhiều liên kết', 'Settings and bulk links')
  el('options').onclick = () => chrome.runtime.openOptionsPage()
  const choice = await settings()
  if (choice.takeover) button('bypass', t('Để trình duyệt tải lượt kế tiếp', 'Let the browser take the next download'), async () => {
    await chrome.storage.local.set({bypassUntil: Date.now() + 60000})
    el('bypass').disabled = true
    el('bypass').textContent = t('Bỏ qua một lượt trong 60 giây', 'Skipping one download for 60 seconds')
  })
  const {recent = []} = await chrome.storage.local.get('recent')
  for (const r of recent) {
    const li = document.createElement('li')
    li.textContent = (r.name ? r.name + ': ' : '') + explain(r.code)
    el('recent').append(li)
  }
  connection().then(text => { el('state').textContent = text })
  await page()
}
start().catch(() => { el('site').textContent = t('Trang này không hỗ trợ.', 'This page is not supported.') })
