const el = id => document.getElementById(id)
function button(id, text, run) {
  const b = el(id)
  b.textContent = text
  b.hidden = false
  b.disabled = false
  b.onclick = run
}
const inPage = async (tabId, func) => (await chrome.scripting.executeScript({target: {tabId}, func}))[0]?.result || []

function state(ok, text) {
  el('state').dataset.ok = ok
  el('state').textContent = text
}
async function connection() {
  const reply = await ping()
  const mine = chrome.runtime.getManifest().version
  if (reply.ok && reply.version === mine) return state(true, reply.app ? 'Đã kết nối' : 'Sẵn sàng, WinApril sẽ tự mở')
  state(false, reply.ok || reply.error === 'version' ? 'Cần cập nhật WinApril' : 'Chưa kết nối')
  el('warn').textContent = reply.ok
    ? `WinApril đang là bản ${reply.version}, tiện ích là ${mine}. Cập nhật WinApril rồi tải lại tiện ích.`
    : explain(reply.error)
  el('warn').hidden = false
}

async function takeoverSwitch() {
  const show = choice => {
    el('takeover').checked = choice.takeover
    el('takeover-note').textContent = choice.takeover
      ? 'Lượt tải của Chrome được chuyển sang WinApril.'
      : 'Đang tắt, Chrome tự tải.'
    el('bypass').hidden = !choice.takeover
  }
  let choice = await settings()
  button('bypass', 'Lượt kế tiếp để Chrome tải', async () => {
    await chrome.storage.local.set({bypassUntil: Date.now() + 60000})
    el('bypass').disabled = true
    el('bypass').textContent = 'Bỏ qua một lượt trong 60 giây'
  })
  show(choice)
  el('takeover').onchange = async () => {
    choice = {...await settings(), takeover: el('takeover').checked}
    await chrome.storage.local.set({settings: choice})
    show(choice)
  }
}

async function page() {
  const [tab] = await chrome.tabs.query({active: true, currentWindow: true})
  const site = link(tab?.url)
  if (!site) return
  el('site').textContent = 'Trang này · ' + site.hostname
  el('here').hidden = false
  const {playerOff = []} = await chrome.storage.local.get('playerOff')
  el('video').checked = !playerOff.includes(site.hostname)
  el('video').onchange = async () => {
    const {playerOff = []} = await chrome.storage.local.get('playerOff')
    const others = playerOff.filter(h => h !== site.hostname)
    await chrome.storage.local.set({playerOff: el('video').checked ? others : [...others, site.hostname]})
  }
  button('collect', 'Tìm tệp trên trang này', async () => {
    const hrefs = await inPage(tab.id, () => [...document.querySelectorAll('a[href]')].map(a => a.href)).catch(() => [])
    const types = [...FILES, ...INSTALLERS]
    const found = [...new Set(hrefs.map(link).filter(u => u && types.includes(typeOf(urlName(u)))).map(u => u.href))].slice(0, 100)
    el('collect').disabled = true
    if (!found.length) { el('collect').textContent = 'Không thấy tệp nào'; return }
    el('collect').hidden = true
    button('send', `Gửi ${found.length} tệp tới WinApril`, async () => {
      el('send').disabled = true
      const reply = await native({v: 2, op: 'add', items: found.map(url => ({id: newId(), url}))})
      el('send').textContent = reply.ok
        ? `Đã thêm ${reply.added}, đã có ${reply.duplicate}, bỏ ${reply.rejected}`
        : explain(reply.error)
    })
  })
}

async function start() {
  el('options').onclick = el('many').onclick = () => chrome.runtime.openOptionsPage()
  await takeoverSwitch()
  const {last} = await chrome.storage.local.get('last')
  // an old reason no longer explains anything
  if (last && Date.now() - last.at < 24 * 3600 * 1000) {
    el('last').textContent = `Vừa rồi Chrome tự tải ${last.name || 'một tệp'}: ${explain(last.code)}`
    el('last').hidden = false
  }
  connection()
  await page()
}
start()
