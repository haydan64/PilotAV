// Exercise real console prompts, durable ownership and sandbox on loopback.
const {isolated,wait,stop,sleep,assert:a,path,fs,once}=require("./harness.cjs");
isolated(async({show,launch,dir,env})=>{
  delete env.PILOTAV_NO_BROWSER;
  const owner=path.join(dir,"PilotAV/Playback/owner.json");
  async function server(name,addr="127.0.0.1:0"){
    const s=await show({PILOTAV_BIND:addr,PILOTAV_DATA:path.join(dir,name)});
    await s.login();
    return {...s,addr:new URL(s.base).host,link:(data,status)=>s.api("playback/link",data,status)};
  }
  async function claim(s){
    const {handle}=await wait(async()=>(await s.link()).find(d=>!d.claimed));
    await s.link({handle,claim:true,output:"Lobby"});
    await wait(()=>fs.existsSync(owner));
    return handle;
  }
  let one=await server("first");
  const two=await server("second"),first=one.addr;
  const player=addr=>launch("playback",addr?{PILOTAV_SHOW:addr}:{});
  let p=player();
  await sleep(650);
  await one.link({invite:"127.0.0.1"});
  const handle=await claim(one), device=async()=>(await one.link())[0];
  const {config}=await device();
  config.grace=5;
  Object.assign(config.outputs[0],{width:854,height:480,volume:0});
  await one.link({handle,output:"Lobby",config});
  a(!(await device()).active);
  await one.link({handle,run:true,startTicket:(await device()).startTicket});
  try{
    await wait(async()=>(await device()).report.renderer?.running);
  }finally{
    const stale=(await device()).startTicket;
    await one.edit("sandbox",{enable:true});
    await wait(async()=>{const d=await device();return !d.report.outputs.length&&!d.pendingStop;});
    a((await one.api()).sandbox&&!(await device()).active);
    await one.edit("sandbox",{enable:false});
    await one.link({handle,run:true,startTicket:stale},409);
    a(!(await device()).active);
  }
  console.log("Managed headless browser launched and stopped by Show Engine");
  await stop(p);await stop(one.p);
  one=await server("first",first);
  const saved=await device();
  a(saved.output==="Lobby"&&saved.config.grace===5&&!saved.active);
  const exit=async p=>(await once(p,"exit",{signal:AbortSignal.timeout(5000)}))[0];
  a.notEqual(await exit(player(two.addr)),0);
  a.deepEqual(await two.link(),[]);
  p=player(first);
  await wait(async()=>(await device()).online);
  await stop(p);
  await one.link({handle,remove:true});
  a(fs.existsSync(owner));
  p=player(first);
  await wait(()=>!fs.existsSync(owner));
  await stop(p);
  p=player(two.addr);
  await claim(two);
  await stop(p);
  a.equal(await exit(launch("playback",{},["--reset"])),0);
  a(!fs.existsSync(owner));
  player(first);
  await claim(one);
  console.log("Invitation, settings, ownership across restarts, refusal, offline release and local reset passed");
}).catch(e=>{console.error(e);process.exitCode=1;});
