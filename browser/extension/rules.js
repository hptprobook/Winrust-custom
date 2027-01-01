// Shared by the worker, the popup and the options page.
const HOST = 'org.winapril.downloads'
// The same list as host/src/downloads/names.rs (a test compares them).
const DANGEROUS = ['appinstaller','application','appref-ms','bat','chm','cmd','com','cpl','diagcab','dll','docm','gadget','hta','inf','jar','js','jse','lnk','msc','msp','pif','pptm','ps1','psm1','reg','scf','scr','settingcontent-ms','sys','url','vb','vbe','vbs','wsf','wsh','xlsm']
// Chrome calls these 'file' until it has checked them.
const INSTALLERS = ['appx','appxbundle','exe','msi','msix','msixbundle']
const FILES = ['7z','aac','apk','avi','bin','bz2','csv','deb','dmg','doc','docx','epub','flac','gz','img','iso','m4a','m4v','mkv','mov','mp3','mp4','mpg','odp','ods','odt','ogg','pdf','pkg','ppt','pptx','rar','rpm','tar','tgz','torrent','wav','webm','wmv','xls','xlsx','xz','zip','zst']
const MEDIA = ['mp4','webm','m3u8','mpd']
// Video sites: a link there is a page for yt-dlp. The same list as host/src/downloads/video.rs (a test compares them).
const PLATFORMS = ['youtube.com','youtu.be','tiktok.com','facebook.com','fb.watch','instagram.com','x.com','twitter.com','vimeo.com','dailymotion.com','dai.ly','twitch.tv','reddit.com','soundcloud.com','bilibili.com','b23.tv']
const QUALITIES = ['best','1080','720','mp3']

const newId = () => Array.from(crypto.getRandomValues(new Uint8Array(16)), b => b.toString(16).padStart(2, '0')).join('')
/** A public HTTP(S) link without a user name or password, or null. */
function link(text) {
  if (typeof text !== 'string' || text.length > 8192) return null
  try {
    const u = new URL(text)
    return /^https?:$/.test(u.protocol) && !u.username && !u.password ? u : null
  } catch { return null }
}
const baseName = path => String(path || '').split(/[\\/]/).pop().replace(/[. ]+$/, '')
const typeOf = name => {
  const base = baseName(name), dot = base.lastIndexOf('.')
  return dot < 0 ? '' : base.slice(dot + 1).toLowerCase()
}
const urlName = u => {
  const last = u.pathname.split('/').pop()
  try { return decodeURIComponent(last) } catch { return last }
}
const onSite = (host, list) => (list || []).some(site => host === site || host.endsWith('.' + site))
const platform = u => (onSite(u.hostname, PLATFORMS) || u.hostname === 'v.redd.it') && ['', 'html', 'php'].includes(typeOf(u.pathname))
/** Google and YouTube: their cookies never leave the browser for a video. */
const privateSite = u => /(^|\.)(google|youtube|youtube-nocookie|googlevideo|googleusercontent|googleapis)\.[a-z]{2,3}(\.[a-z]{2})?$/.test(u.hostname) || onSite(u.hostname, ['youtu.be'])
/** Host names from what someone typed: one per line, comma or space. */
const sites = text => [...new Set(String(text || '').toLowerCase().split(/[\s,]+/).map(s => {
  const u = link(s.includes('://') ? s : 'https://' + s.replace(/^\*\./, ''))
  return u && u.hostname.includes('.') ? u.hostname : ''
}).filter(Boolean))].slice(0, 200)
const types = text => [...new Set(String(text || '').toLowerCase().split(/[\s,]+/).map(s => s.replace(/^\*?\./, '')).filter(s => /^[a-z0-9-]{1,20}$/.test(s)))].slice(0, 100)

const DEFAULTS = {takeover: true, scope: 'all', sites: [], excludeSites: [], excludeTypes: []}
const settings = async () => ({...DEFAULTS, ...(await chrome.storage.local.get('settings')).settings})

/** Why the browser keeps this download; '' when WinApril may take it over. There is no size limit. */
function keeps(item, choice, method) {
  if (!choice.takeover) return 'off'
  if (item.incognito) return 'incognito'
  if (item.byExtensionId) return 'extension'
  if (item.state !== 'in_progress' || item.paused) return 'state'
  const url = link(item.finalUrl || item.url)
  if (!url || !link(item.url)) return 'scheme'
  // not seen (a download link, or a sleeping worker): WinApril must then get the very same size
  if (method === 'POST' || (!method && !(item.totalBytes > 0))) return 'method'
  if (/^(text\/html|application\/xhtml)/i.test(item.mime || '')) return 'page'
  const names = [typeOf(item.filename), typeOf(urlName(url))]
  if (names.some(x => DANGEROUS.includes(x))) return 'dangerous'
  const unchecked = item.danger === 'file' && names.some(x => INSTALLERS.includes(x))
  if (item.danger !== 'safe' && item.danger !== 'accepted' && !unchecked) return 'dangerous'
  if (names.some(x => x === 'm3u8' || x === 'mpd')) return 'type'
  if (names.some(x => choice.excludeTypes.includes(x))) return 'excluded'
  const from = link(item.referrer)
  const hosts = [url.hostname, from?.hostname].filter(Boolean)
  if (hosts.some(h => onSite(h, choice.excludeSites))) return 'excluded'
  if (choice.scope === 'selected' && !hosts.some(h => onSite(h, choice.sites))) return 'site'
  return ''
}

function explain(code) {
  const text = {
    not_registered: 'Chưa kết nối: mở WinApril › Tải xuống › Trình duyệt, bấm Kết nối.',
    forbidden: 'Cầu nối không nhận tiện ích này. Hãy nạp tiện ích từ thư mục của WinApril.',
    no_answer: 'Cầu nối không phản hồi. Hãy cập nhật WinApril hoặc kết nối lại.',
    timeout: 'WinApril phản hồi quá chậm.',
    version: 'WinApril và tiện ích khác phiên bản: cập nhật rồi tải lại tiện ích.',
    app: 'Không mở được WinApril.',
    dangerous: 'Tệp script hoặc bị Chrome cảnh báo.',
    auth: 'Máy chủ từ chối, kể cả khi gửi kèm đăng nhập.',
    html: 'Máy chủ trả về trang web, không phải tệp.',
    size: 'Kích thước khác với Chrome nhận.',
    gone: 'Liên kết không còn hoặc đã hết hạn.',
    server: 'Máy chủ báo lỗi.',
    network: 'Lỗi mạng.',
    redirect: 'Chuyển hướng không an toàn.',
    duplicate: 'Liên kết đã có trong hàng đợi.',
    full: 'Hàng đợi WinApril đã đầy.',
    disk: 'WinApril không ghi được hàng đợi.',
    protected: 'Nội dung được bảo vệ: không hỗ trợ.',
    unsupported: 'Không hỗ trợ (trực tiếp, mã hóa hoặc định dạng lạ).',
    type: 'Loại liên kết không được hỗ trợ.',
    cancelled: 'Đã hủy trong WinApril.',
    method: 'Tệp gửi qua biểu mẫu.',
    scheme: 'Tệp được tạo ngay trong trang (blob:).',
    page: 'Đây là một trang web.',
    excluded: 'Bị loại trong Cài đặt.',
    site: 'Trang này chưa được chọn trong Cài đặt.'
  }
  return text[code] || 'Không thực hiện được.'
}

async function native(message, ms = 20000) {
  let timer
  try {
    const reply = await Promise.race([
      chrome.runtime.sendNativeMessage(HOST, message),
      new Promise((_, no) => { timer = setTimeout(() => no(Error('timeout')), ms) })
    ])
    if (!reply || typeof reply.ok !== 'boolean' || (message.id && reply.id !== message.id)) return {ok: false, error: 'no_answer'}
    return reply
  } catch (e) {
    const m = String(e?.message)
    return {ok: false, error: /not found/.test(m) ? 'not_registered' : /forbidden/.test(m) ? 'forbidden' : m === 'timeout' ? 'timeout' : 'no_answer'}
  } finally { clearTimeout(timer) }
}
const ping = () => native({v: 2, op: 'ping', browser: /Edg\//.test(globalThis.navigator?.userAgent || '') ? 'edge' : 'chrome', extension: chrome.runtime.getManifest().version}, 8000)
