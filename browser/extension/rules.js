// Shared by the worker, the popup and the options page.
const HOST = 'org.winapril.downloads'
// The same list as host/src/downloads/names.rs (a test compares them).
const DANGEROUS = ['appinstaller','application','appref-ms','appx','appxbundle','bat','chm','cmd','com','cpl','diagcab','dll','docm','exe','gadget','hta','inf','jar','js','jse','lnk','msc','msi','msix','msixbundle','msp','pif','pptm','ps1','psm1','reg','scf','scr','settingcontent-ms','sys','url','vb','vbe','vbs','wsf','wsh','xlsm']
const FILES = ['7z','aac','apk','avi','bin','bz2','csv','deb','dmg','doc','docx','epub','flac','gz','img','iso','m4a','m4v','mkv','mov','mp3','mp4','mpg','odp','ods','odt','ogg','pdf','pkg','ppt','pptx','rar','rpm','tar','tgz','torrent','wav','webm','wmv','xls','xlsx','xz','zip','zst']
const MEDIA = ['mp4','webm','m3u8','mpd']
const vi = chrome.i18n.getUILanguage().startsWith('vi')
const t = (a, b) => vi ? a : b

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
/** Host names from what someone typed: one per line, comma or space. */
const sites = text => [...new Set(String(text || '').toLowerCase().split(/[\s,]+/).map(s => {
  const u = link(s.includes('://') ? s : 'https://' + s.replace(/^\*\./, ''))
  return u && u.hostname.includes('.') ? u.hostname : ''
}).filter(Boolean))].slice(0, 200)
const types = text => [...new Set(String(text || '').toLowerCase().split(/[\s,]+/).map(s => s.replace(/^\*?\./, '')).filter(s => /^[a-z0-9-]{1,20}$/.test(s)))].slice(0, 100)

const DEFAULTS = {takeover: false, scope: 'all', sites: [], excludeSites: [], excludeTypes: []}
const settings = async () => ({...DEFAULTS, ...(await chrome.storage.local.get('settings')).settings})

/** Why the browser keeps this download; '' when WinApril may take it over. There is no size limit. */
function keeps(item, choice, method) {
  if (!choice.takeover) return 'off'
  if (item.incognito) return 'incognito'
  if (item.byExtensionId) return 'extension'
  if (item.state !== 'in_progress' || item.paused) return 'state'
  if (item.danger !== 'safe' && item.danger !== 'accepted') return 'dangerous'
  const url = link(item.finalUrl || item.url)
  if (!url || !link(item.url)) return 'scheme'
  // unknown means the request was not seen: it may have been a form post
  if (method !== 'GET') return 'method'
  if (/^(text\/html|application\/xhtml)/i.test(item.mime || '')) return 'page'
  const names = [typeOf(item.filename), typeOf(urlName(url))]
  if (names.some(x => DANGEROUS.includes(x))) return 'dangerous'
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
    not_registered: t('Chưa kết nối: mở WinApril › Tải xuống › Trình duyệt, bấm Kết nối.', 'Not connected: open WinApril › Downloads › Browsers and press Connect.'),
    forbidden: t('Cầu nối không nhận tiện ích này. Hãy nạp tiện ích từ thư mục của WinApril.', 'The bridge refuses this extension. Load it from WinApril’s folder.'),
    no_answer: t('Cầu nối không phản hồi. Hãy cài lại hoặc kết nối lại.', 'The bridge did not answer. Reinstall or reconnect.'),
    timeout: t('WinApril phản hồi quá chậm.', 'WinApril took too long to answer.'),
    version: t('WinApril và tiện ích khác phiên bản: cập nhật rồi bấm ↻ tiện ích.', 'WinApril and the extension differ in version: update, then reload the extension.'),
    app: t('Không mở được WinApril.', 'WinApril could not be started.'),
    dangerous: t('Tệp chạy được: để trình duyệt tải.', 'Runnable file: the browser keeps it.'),
    auth: t('Cần đăng nhập: để trình duyệt tải.', 'Sign-in needed: the browser keeps it.'),
    html: t('Máy chủ trả về trang web, không phải tệp.', 'The server returned a web page, not a file.'),
    size: t('Kích thước khác với trình duyệt nhận.', 'The size differs from what the browser got.'),
    gone: t('Liên kết không còn hoặc đã hết hạn.', 'The link is gone or expired.'),
    server: t('Máy chủ báo lỗi.', 'The server reported an error.'),
    network: t('Lỗi mạng.', 'Network error.'),
    redirect: t('Chuyển hướng không an toàn.', 'Unsafe redirect.'),
    duplicate: t('Liên kết đã có trong hàng đợi.', 'The link is already queued.'),
    full: t('Hàng đợi WinApril đã đầy.', 'The WinApril queue is full.'),
    disk: t('WinApril không ghi được hàng đợi.', 'WinApril cannot write its queue.'),
    protected: t('Nội dung được bảo vệ: không hỗ trợ.', 'Protected content: not supported.'),
    unsupported: t('Không hỗ trợ (trực tiếp, mã hóa hoặc định dạng lạ).', 'Not supported (live, encrypted or unknown format).'),
    type: t('Loại liên kết không được hỗ trợ.', 'This kind of link is not supported.'),
    cancelled: t('Đã hủy trong WinApril.', 'Cancelled in WinApril.')
  }
  return text[code] || t('Không thực hiện được.', 'It did not work.')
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
