// Shared disposable profiles and localhost-only console client.
const fs=require("node:fs"), path=require("node:path"), assert=require("node:assert/strict");
const {spawn}=require("node:child_process"), {once}=require("node:events");
const {setTimeout:sleep}=require("node:timers/promises");
const ext=process.platform==="win32"?".exe":"";
const exe=role=>path.resolve("target",process.argv.includes("--release")?"release":"debug","pilotav-"+role+ext);
async function wait(check,ms=10000){
  const until=performance.now()+ms;
  while(performance.now()<until){const v=await check();if(v)return v;await sleep(50);}
  throw Error("Timeout "+check);
}
async function stop(p){
  if(p && p.exitCode===null && p.signalCode===null){
    const exit=once(p,"exit");
    p.kill(); await exit;
  }
}
async function isolated(fn){
  const dir=fs.mkdtempSync(path.resolve("target/test-")), children=[], sockets=[];
  const env={...Object.fromEntries(Object.entries(process.env).filter(([k])=>!k.startsWith("PILOTAV_"))),
    LOCALAPPDATA:dir,XDG_STATE_HOME:dir,PILOTAV_CACHE:path.join(dir,"cache"),PILOTAV_DATA:dir,
    PILOTAV_BIND:"127.0.0.1:0",PILOTAV_DEST:"127.0.0.1",PILOTAV_INTERFACE:"127.0.0.1",
    PILOTAV_OBS_ADDR:"127.0.0.1:0",PILOTAV_OPERATOR:"operator-test",PILOTAV_VIEWER:"viewer-test-123",
    PILOTAV_PLAYBACK_PORT:"0",PILOTAV_TEST_HEADLESS:"1",PILOTAV_TEST_LOOPBACK:"1",PILOTAV_NO_BROWSER:"1"};
  if(process.argv.includes("--installed")){
    for(const k of Object.keys(env))if(!/^(PILOTAV_|ProgramFiles(?:\(x86\))?$|SystemRoot$|WINDIR$|TEMP$|TMP$|LOCALAPPDATA$|XDG_STATE_HOME$)/i.test(k))delete env[k];
    env.PATH="";
    require("node:child_process").execFileSync(path.resolve("target/installer/PilotAV-Setup"+ext),["both",dir],{env,windowsHide:true});
  }else if(process.argv.includes("--copy")){
    fs.copyFileSync(exe("show"),path.join(dir,path.basename(exe("show"))));
  }
  function launch(role,opts={},args=[]){
    const binary=process.argv.includes("--installed")||process.argv.includes("--copy")?path.join(dir,path.basename(exe(role))):exe(role);
    const p=spawn(binary,args,{env:{...env,...opts},windowsHide:true,stdio:["pipe","pipe","inherit"]});
    children.push(p);
    p.lines=[];
    let text="";
    p.stdout.on("data",b=>{text+=b;const lines=text.split("\n");text=lines.pop();p.lines.push(...lines);});
    return p;
  }
  async function show(opts={}){
    const p=launch("show",opts,["--stdin-shutdown"]);
    const base=await wait(()=>{if(p.exitCode!=null)throw Error("Startup failed");return p.lines.join("").match(/http:\/\/127\.0\.0\.1:\d+/)?.[0]});
    let token="";
    async function api(route="state",data,status=200,headers={}){
      const binary=Buffer.isBuffer(data);
      const res=await fetch(base+"/"+route,{method:data===undefined?"GET":"POST",
        headers:{Authorization:token,"Content-Type":binary?"application/octet-stream":"application/json",...headers},
        body:binary?data:JSON.stringify(data),signal:AbortSignal.timeout(8000)});
      const text=await res.text();
      if(Array.isArray(status)){assert(status.includes(res.status),text.slice(0,300));return res.status;}
      assert.equal(res.status,status,route+" "+(binary?"archive":JSON.stringify(data)?.slice(0,240))+" "+text.slice(0,300));
      return res.ok && text?JSON.parse(text):text;
    }
    async function login(user="operator"){
      token=(await api("login",{user,password:env["PILOTAV_"+user.toUpperCase()]})).token;
      return token;
    }
    async function edit(op,{status=200,selection=[],...fields}={}){
      return api("action",{rev:(await api()).rev,selection,sheet:"Main",action:{op,...fields}},status);
    }
    return {p,base,login,api,edit};
  }
  async function receiver(port, multicast=false){
    const s=require("node:dgram").createSocket("udp4");
    sockets.push(s);
    const queue=[];
    let waiter;
    s.on("message",(packet,source)=>{
      const data={packet,source,at:performance.now()};
      if(waiter)waiter(data);
      else if(queue.length<8192)queue.push(data);
    });
    s.bind(port,multicast?"0.0.0.0":"127.0.0.1");await once(s,"listening");
    if(multicast)s.addMembership("239.255.1.44","127.0.0.1");
    async function receive(ms=2000){
      if(queue.length)return queue.shift();
      assert.ok(!waiter);
      return new Promise((resolve,reject)=>{
        const id=setTimeout(()=>{waiter=null;reject(Error("UDP timeout"));},ms);
        waiter=data=>{clearTimeout(id);waiter=null;resolve(data);};
      });
    }
    return {s,receive,packet:async ms=>(await receive(ms)).packet};
  }
  try{return await fn({dir,env,show,launch,receiver});}
  finally{
    for(const s of sockets)s.close();
    for(const p of children.reverse())await stop(p);
    fs.rmSync(dir,{recursive:true,force:true,maxRetries:40,retryDelay:25});
  }
}
module.exports={isolated,stop,exe,sleep,wait,assert,path,fs,once};
