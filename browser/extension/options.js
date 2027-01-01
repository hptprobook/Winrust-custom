const el = id => document.getElementById(id)

let choice
async function show() {
  choice = await settings()
  el('takeover').checked = choice.takeover
  document.querySelector(`input[value="${choice.scope}"]`).checked = true
  for (const id of ['sites', 'excludeSites']) el(id).value = choice[id].join('\n')
  el('excludeTypes').value = choice.excludeTypes.join(', ')
}
async function store(change) {
  choice = {...await settings(), ...change}
  await chrome.storage.local.set({settings: choice})
}
el('takeover').onchange = () => store({takeover: el('takeover').checked})
el('save').onclick = async () => {
  await store({
    scope: document.querySelector('input[name=scope]:checked')?.value === 'selected' ? 'selected' : 'all',
    sites: sites(el('sites').value), excludeSites: sites(el('excludeSites').value), excludeTypes: types(el('excludeTypes').value)
  })
  await show()
  el('saved').textContent = 'Đã lưu.'
}
el('add').onclick = async () => {
  const lines = el('links').value.split(/\s+/).filter(Boolean)
  const found = [...new Set(lines.map(link).filter(Boolean).map(u => u.href))]
  if (!found.length || found.length > 100) {
    el('added').textContent = 'Cần từ 1 đến 100 liên kết HTTP(S).'
    return
  }
  el('add').disabled = true
  const reply = await native({v: 2, op: 'add', items: found.map(url => ({id: newId(), url}))})
  el('add').disabled = false
  el('added').textContent = reply.ok
    ? `Đã thêm ${reply.added}, đã có ${reply.duplicate}, bỏ ${reply.rejected}.`
    : explain(reply.error)
  if (reply.ok && !reply.rejected) el('links').value = ''
}
show()
