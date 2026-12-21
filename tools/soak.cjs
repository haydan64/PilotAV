// Disposable mixed workload, sandboxed unless --wire (localhost).
const {isolated,sleep,assert:a,fs,path}=require("./harness.cjs");
const {timeline,frames}=require("./rig.cjs");
const exec=require("node:util").promisify(require("node:child_process").execFile);
const wire=process.argv.includes("--wire");
const seconds=Number(process.argv.slice(2).find(k=>!k.startsWith("--"))??3600);
a(Number.isInteger(seconds)&&seconds>=3&&seconds<=86400);
process.argv.push("--release","--copy");
async function resources(pid){
  if(process.platform!=="win32")return {};
  const {stdout}=await exec("powershell.exe",["-NoProfile","-NonInteractive","-Command",
    "Get-Process -Id "+pid+" | Select-Object CPU,WorkingSet64,PrivateMemorySize64,PeakWorkingSet64 | ConvertTo-Json -Compress"],{windowsHide:true});
  const r=JSON.parse(stdout);
  return {cpu:r.CPU,rss:r.WorkingSet64,private:r.PrivateMemorySize64,peak_rss:r.PeakWorkingSet64};
}
isolated(async({dir,receiver,show})=>{
  const {api,edit,p,login}=await show();
  await login();
  await edit("sandbox",{enable:!wire});
  for(let i=0;i<5;i++)await edit("patch",{first:i*100+1,count:100,fixture:{label:"Test",profile:"RGB",universe:i+1,address:1}});
  await edit("group",{id:1,members:"1 Thru 500"});
  await timeline(edit,0,"Main","intensity",seconds+120);
  await edit("transport",{index:0,mode:"play"});
  let n=0,ended=false;
  const start=performance.now(),elapsed=()=>(performance.now()-start)/1000;
  async function report(s,completed){
    console.log(JSON.stringify({completed,elapsed:elapsed(),position:s.positions[0],timing:s.timing,usage:await resources(p.pid)}));
  }
  const packets=wire&&frames(await receiver(5568),[1,2,3,4,5],seconds).then(()=>ended=true);
  if(wire)await edit("arm",{enable:true});
  while(elapsed()<seconds){
    const reads=Promise.all([api(),api()]);
    if(n%10===0)await edit("group",{id:2,members:"1 Thru "+(100+n%400)});
    if(n%60===0)await edit("save",{name:"Soak"});
    const states=await reads;
    for(const s of states)a(s.playing[0]&&s.sandbox===!wire&&s.armed===wire);
    a(!ended,"Unexpected early termination");
    if(n%30===0||n===5)await report(states[1]);
    n++;await sleep(1000);
  }
  if(wire){await edit("arm",{enable:false});await packets;}
  await report(await api(),n);
  const save=()=>edit("save",{name:"Soak"});
  await save();
  const {rev}=await api(),actions=[{op:"save",name:"Soak"},{op:"group",id:3,members:"1 Thru 4"}];
  const results=await Promise.all(actions.map(action=>api("action",{rev,action},[200,409])));
  a.deepEqual([...results].sort(),[200,409]);
  await api("action",{rev:(await api()).rev,action:actions[results.indexOf(409)]});
  a((await api()).playing[0]);
  await save();
  await edit("group",{id:3,members:"5 Thru 9"});
  await save();
  const primary=path.join(dir,"Soak.pilotav");
  await edit("open",{name:"Soak",backup:false,autosave:false});
  a.deepEqual((await api()).show.patch.groups[3],[5,6,7,8,9]);
  fs.writeFileSync(primary,"simulated interrupted write");
  await edit("open",{name:"Soak",backup:true,autosave:false});
  const s=await api();
  a.deepEqual(s.show.patch.groups[3],[1,2,3,4]);
  a(!s.armed&&!s.playing.some(Boolean));
  a.equal(Object.keys(s.values).length,500);
  await edit("save",{name:"Rescued"});
  a.equal(fs.readFileSync(primary,"utf8"),"simulated interrupted write");
  console.log("Conflicting save/edit, backup recovery and disarmed restore passed");
}).catch(e=>{console.error(e);process.exitCode=1;});
