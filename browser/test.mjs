// Node-only protocol tests with fake extension APIs. No browser, network or registry access.
import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {createHash,webcrypto} from 'node:crypto'
import {runInNewContext,Script} from 'node:vm'
const read = name => readFileSync(new URL(name,import.meta.url),'utf8')
const manifest = JSON.parse(read('extension/manifest.json'))
const native = JSON.parse(read('native.json'))
const id = createHash('sha256').update(Buffer.from(manifest.key,'base64')).digest('hex').slice(0,32)
  .replace(/./g,d=>String.fromCharCode(97+parseInt(d,16)))
test('pinned identity, optional site access and exact host registration',()=>{
  assert.equal(manifest.manifest_version,3)
  assert.deepEqual(manifest.permissions,['activeTab','scripting','nativeMessaging'])
  assert.deepEqual(manifest.optional_host_permissions,['https://*/*','http://*/*'])
  assert.equal(manifest.host_permissions,undefined)
  assert.equal(manifest.content_scripts,undefined)
  assert.deepEqual(native.allowed_origins,['chrome-extension://'+id+'/'])
  assert.equal(native.path,'WinAprilNative.exe')
  const installer=read('../installer/WinApril.iss')
  for(const vendor of ['Google\\Chrome','Microsoft\\Edge']) {
    const line=installer.split('\n').find(l=>l.includes(vendor+'\\NativeMessagingHosts\\'+native.name))
    assert.match(line,/HKCU;.*uninsdeletekey; Tasks: bridge/)
  }
  assert.match(installer,/Name: "bridge".*unchecked/)
  new Script(read('extension/popup.js'))
})
test('worker checks origin grant, frame, response ID and failure',async()=>{
  let handler,grant=true,calls=0,ack
  const chrome={runtime:{id,onMessage:{addListener:f=>handler=f},async sendNativeMessage(name,obj){
    calls++;assert.equal(name,native.name);assert.deepEqual(Object.keys(obj),['id','url']);return ack(obj)
  }},permissions:{contains:async()=>grant},tabs:{onUpdated:{addListener(){}}}}
  runInNewContext(read('extension/worker.js'),{chrome,URL})
  const sender={tab:{id:3},id,frameId:0,url:'https://site.test/'}
  const msg={id:'a'.repeat(32),url:'https://video.test/movie.webm?x=1'}
  const send=()=>new Promise(resolve=>{if(!handler(msg,sender,resolve))resolve(false)})
  ack=o=>({id:o.id,ok:true});assert.equal(await send(),true)
  ack=()=>({id:'bad',ok:true});assert.equal(await send(),false)
  ack=()=>{throw Error()};assert.equal(await send(),false)
  grant=false;assert.equal(await send(),false);grant=true
  sender.frameId=3;assert.equal(await send(),false);sender.frameId=0
  for(const url of ['blob:https://site.test/a','file:///x.mp4','https://name:x@site.test/a.mp4','https://site.test/v.exe']){
    msg.url=url;assert.equal(await send(),false)
  }
  assert.equal(calls,3)
})
test('players are independent, retries reuse the ID and protected players stay disabled',async()=>{
  const buttons=[],sent=[]
  const videos=['1.mp4','2.m3u8','3.webm'].map((name,i)=>({currentSrc:'https://site.test/'+name,
    isConnected:true,mediaKeys:i===2?{}:null,getBoundingClientRect:()=>({width:320,height:180,top:0,left:0,bottom:180})}))
  const document={querySelectorAll:()=>videos,documentElement:{append(){}},createElement:()=>({style:{},attachShadow(){return {append:b=>buttons.push(b)}}})}
  const chrome={i18n:{getUILanguage:()=> 'vi'},runtime:{onMessage:{addListener(){}},sendMessage:async m=>{sent.push(m);return sent.length>1}}}
  runInNewContext(read('extension/players.js'),{chrome,document,innerHeight:900,setInterval(){},URL,crypto:webcrypto,confirm:()=>true,prompt(){}})
  assert.equal(buttons.length,3);assert.equal(buttons[2].disabled,true)
  await buttons[0].onclick({isTrusted:false});assert.equal(sent.length,0)
  for(const i of [0,0,0,1,2])await buttons[i].onclick({isTrusted:true})
  assert.equal(sent.length,3);assert.equal(sent[0].id,sent[1].id);assert.notEqual(sent[1].id,sent[2].id)
})
