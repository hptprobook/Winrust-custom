;(() => {
  if (globalThis.winAprilActive) return
  globalThis.winAprilActive = true
  const vi = chrome.i18n.getUILanguage().startsWith('vi')
  const items = new Map()
  const label = vi ? 'Tải bằng WinApril' : 'Save with WinApril'
  function attach(video) {
    const host = document.createElement('div')
    host.style.cssText='position:fixed;z-index:2147483646'
    const shadow = host.attachShadow({mode:'closed'})
    const button = document.createElement('button')
    button.style.cssText='font:600 14px system-ui;color:white;background:#164992;border:1px solid white;border-radius:7px;padding:8px 12px;cursor:pointer'
    shadow.append(button)
    document.documentElement.append(host)
    const item={host,button}
    items.set(video,item)
    button.onclick=async e=>{
      if (!e.isTrusted || !item.url || item.busy) return
      const {url,id}=item
      if (item.saved) return
      if (!confirm((vi?'Bạn có quyền tải video này?':'Do you have permission to save this video?')+'\n'+new URL(url).hostname)) return
      item.busy=button.disabled=true
      const ok=await chrome.runtime.sendMessage({url,id}).catch(()=>false)
      if (item.id!==id) return
      item.busy=button.disabled=false
      item.saved=ok
      button.textContent=ok?(vi?'Đã xếp hàng · Mở WinApril':'Queued · Open WinApril'):(vi?'Thử lại':'Retry')
      if (!ok) prompt(vi?'Chưa xác nhận. Kiểm tra hàng đợi trước khi sao chép liên kết.':'No confirmation. Check the queue before copying this link.',url)
    }
    return item
  }
  function update() {
    for (const [v,item] of items) if (!v.isConnected) {item.host.remove();items.delete(v)}
    for (const v of document.querySelectorAll('video')) {
      const item=items.get(v)||attach(v)
      const r=v.getBoundingClientRect()
      item.host.hidden=r.width<160||r.height<90||r.bottom<30||r.top>innerHeight
      item.host.style.top=Math.max(0,r.top+8)+'px'
      item.host.style.left=Math.max(0,r.left+8)+'px'
      const src=v.currentSrc||v.src||v.querySelector('source')?.src||''
      if (item.src===src && item.protected===!!v.mediaKeys) continue
      item.src=src
      item.protected=!!v.mediaKeys
      item.url=null
      item.id=Array.from(crypto.getRandomValues(new Uint8Array(16)),b=>b.toString(16).padStart(2,"0")).join("")
      item.busy=item.saved=false
      try {
        const u=new URL(src)
        if (!item.protected && /^https?:$/.test(u.protocol) && !u.username && !u.password && /\.(mp4|webm|m3u8|mpd)$/i.test(u.pathname)) item.url=u.href
      } catch {}
      item.button.disabled=!item.url
      item.button.textContent=item.url?label:(vi?'Không hỗ trợ':'Unsupported')
    }
  }
  const timer=setInterval(update,400)
  update()
  chrome.runtime.onMessage.addListener(function off(msg){
    if (!msg.disable) return
    clearInterval(timer)
    for (const {host} of items.values()) host.remove()
    chrome.runtime.onMessage.removeListener(off)
    globalThis.winAprilActive=false
  })
})()
