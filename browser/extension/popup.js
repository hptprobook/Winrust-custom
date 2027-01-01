const vi = chrome.i18n.getUILanguage().startsWith('vi')
const button = document.querySelector('button')
const info = document.querySelector('p')
async function setup() {
  const [tab] = await chrome.tabs.query({active:true,currentWindow:true})
  const site = new URL(tab.url)
  if (!/^https?:$/.test(site.protocol)) throw Error()
  const origins = [site.protocol + '//' + site.hostname + '/*']
  const on = await chrome.permissions.contains({origins})
  info.textContent = site.hostname + (vi ? ' · Chỉ tải video bạn có quyền lưu.' : ' · Only save videos you have permission to download.')
  button.textContent = on ? (vi ? 'Tắt trên trang này' : 'Disable on this site') : (vi ? 'Bật trên trang này' : 'Enable on this site')
  button.disabled = false
  button.onclick = async () => {
    if (on) {
      await chrome.permissions.remove({origins})
      await chrome.tabs.sendMessage(tab.id,{disable:true}).catch(()=>{})
    } else if (await chrome.permissions.request({origins})) {
      await chrome.scripting.executeScript({target:{tabId:tab.id},files:['players.js']})
    }
    window.close()
  }
}
setup().catch(()=>{info.textContent=vi?'Trang không hỗ trợ':'Unsupported page'})
