const allowed = url => {
  const u = new URL(url)
  return /^https?:$/.test(u.protocol) && !u.username && !u.password &&
    chrome.permissions.contains({origins:[u.protocol+'//'+u.hostname+'/*']})
}
chrome.tabs.onUpdated.addListener(async (tabId, change, tab) => {
  if (change.status === 'complete' && tab.url && await allowed(tab.url)) {
    await chrome.scripting.executeScript({target:{tabId},files:['players.js']}).catch(()=>{})
  }
})
chrome.runtime.onMessage.addListener((msg, sender, reply) => {
  if (sender.id !== chrome.runtime.id || !sender.tab || sender.frameId !== 0) return false
  async function enqueue() {
    const {id,url} = msg
    if (!/^[0-9a-f]{32}$/.test(id) || url.length > 8192 || !await allowed(sender.url)) return false
    const u = new URL(url)
    if (!/^https?:$/.test(u.protocol) || u.username || u.password || !/\.(mp4|webm|m3u8|mpd)$/i.test(u.pathname)) return false
    const ack = await chrome.runtime.sendNativeMessage('org.winapril.downloads',{id,url})
    return ack?.id === id && ack.ok === true
  }
  enqueue().then(reply,()=>reply(false))
  return true
})
