const el = id => document.getElementById(id)
const NEEDS = {permissions: ['downloads', 'webRequest'], origins: ['http://*/*', 'https://*/*']}
const say = {
  't-take': t('Tự chuyển lượt tải của trình duyệt sang WinApril', 'Hand browser downloads to WinApril automatically'),
  't-explain': t('Cần quyền xem lượt tải và địa chỉ yêu cầu trên mọi trang (để biết đó không phải biểu mẫu gửi đi, kể cả khi tệp nằm ở máy chủ khác). Chỉ liên kết tải công khai được chuyển; lượt cần đăng nhập, tệp chạy được, cửa sổ ẩn danh vẫn do trình duyệt tải. Tắt đi có thể phải bật lại nút video ở từng trang.', 'Needs to see downloads and request addresses on all sites (to tell that a file did not come from a form post, also when it is served elsewhere). Only public links move; sign-in downloads, runnable files and private windows stay in the browser. Turning it off may require turning video buttons on again per site.'),
  't-all': t('Mọi trang web', 'All websites'), 't-selected': t('Chỉ các trang đã chọn', 'Selected websites only'),
  't-sites': t('Trang đã chọn (mỗi dòng một tên miền)', 'Selected websites (one domain per line)'),
  't-exsites': t('Không bao giờ chuyển từ các trang này', 'Never take over from these websites'),
  't-extypes': t('Không chuyển các loại tệp này (vd. pdf, jpg)', 'Leave these file types to the browser (e.g. pdf, jpg)'),
  't-bulk': t('Thêm nhiều liên kết', 'Add many links'),
  't-links': t('Dán tối đa 100 liên kết công khai, mỗi dòng một liên kết', 'Paste up to 100 public links, one per line'),
  save: t('Lưu', 'Save'), add: t('Thêm vào WinApril', 'Add to WinApril')
}
for (const [id, text] of Object.entries(say)) el(id).textContent = text

let choice
const allowed = () => chrome.permissions.contains(NEEDS)
async function show() {
  choice = await settings()
  const on = choice.takeover && await allowed()
  el('takeover').textContent = on ? t('Tắt tự chuyển', 'Turn off') : t('Cho phép và bật', 'Allow and turn on')
  el('takeover-state').textContent = on ? t('Đang bật.', 'On.') : t('Đang tắt.', 'Off.')
  el('takeover').setAttribute('aria-pressed', String(on))
  document.querySelector(`input[value="${choice.scope}"]`).checked = true
  for (const id of ['sites', 'excludeSites']) el(id).value = choice[id].join('\n')
  el('excludeTypes').value = choice.excludeTypes.join(', ')
}
async function store(change) {
  choice = {...choice, ...change}
  await chrome.storage.local.set({settings: choice})
}
el('takeover').onclick = async () => {
  if (el('takeover').getAttribute('aria-pressed') === 'true') {
    await store({takeover: false})
    await chrome.permissions.remove(NEEDS).catch(() => {})
  } else if (await chrome.permissions.request(NEEDS)) {
    // asked straight from the click: the browser refuses a later request
    await store({takeover: true})
  }
  await chrome.runtime.sendMessage({type: 'sync'})
  await show()
}
el('save').onclick = async () => {
  await store({
    scope: document.querySelector('input[name=scope]:checked')?.value === 'selected' ? 'selected' : 'all',
    sites: sites(el('sites').value), excludeSites: sites(el('excludeSites').value), excludeTypes: types(el('excludeTypes').value)
  })
  await show()
  el('saved').textContent = t('Đã lưu.', 'Saved.')
}
el('add').onclick = async () => {
  const lines = el('links').value.split(/\s+/).filter(Boolean)
  const found = [...new Set(lines.map(link).filter(Boolean).map(u => u.href))]
  if (!found.length || found.length > 100) {
    el('added').textContent = t('Cần từ 1 đến 100 liên kết HTTP(S).', 'Give 1 to 100 HTTP(S) links.')
    return
  }
  el('add').disabled = true
  const reply = await native({v: 2, op: 'add', items: found.map(url => ({id: newId(), url}))})
  el('add').disabled = false
  el('added').textContent = reply.ok
    ? t(`Đã thêm ${reply.added}, đã có ${reply.duplicate}, bỏ ${reply.rejected}.`, `Added ${reply.added}, already there ${reply.duplicate}, refused ${reply.rejected}.`)
    : explain(reply.error)
  if (reply.ok && !reply.rejected) el('links').value = ''
}
show()
