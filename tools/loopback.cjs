// Disposable Show Engine integration test. Requires free loopback UDP 5568.
const {isolated,wait,assert:a,sleep,fs,path,once}=require("./harness.cjs");
const {randomUUID,createHmac,timingSafeEqual}=require("node:crypto");
const {timeline,frames,median}=require("./rig.cjs");
const flag=k=>process.argv.includes("--"+k);
const next=(prev,p)=>a.equal(p[111],(prev[111]+1)%256);
isolated(async({show,receiver,dir})=>{
  a(!(flag("stall")&&flag("release")),"Debug builds only for stall");
  const udp=await receiver(5568),broken=path.join(dir,"Broken.pilotav");
  fs.writeFileSync(broken,"truncated");
  const {p,api,edit,login}=await show({PILOTAV_START:"Broken"});
  await login();
  a((await api()).recovery);
  await edit("save",{name:"Recovered"});
  a(!(await api()).recovery&&fs.readFileSync(broken,"utf8")==="truncated");
  for(const u of [1,2])await edit("patch",{first:u,count:1,fixture:{label:"Test",profile:"RGB",universe:u,address:1}});
  await edit("lighting",{settings:{priority:105,overrides:{2:0},disabled:[2]}});
  const arm=enable=>edit("arm",{enable});
  await arm(true);
  let prev=await udp.packet();
  a(prev[125]===0&&prev.length===638&&prev[108]===105&&prev.readUInt16BE(113)===1);
  a.deepEqual(prev.subarray(22,38),fs.readFileSync(path.join(dir,"controller.cid")));
  await edit("sandbox",{enable:true});
  let count=0;
  for(let i=0;i<100&&count<3;i++){
    const packet=await udp.packet();
    next(prev,packet);prev=packet;
    a.equal(packet.readUInt16BE(113),1);
    if(packet[112]===64)count++;
  }
  a.equal(count,3);
  a.match(await edit("arm",{enable:true,status:400}),/rehearsal/);
  a.match(await edit("obs",{index:0,status:400}),/rehearsal/);
  a.match(await api("playback/link",{run:true,handle:"fake"},400),/rehearsal/);
  await edit("sandbox",{enable:false});
  a(!(await api()).armed);
  await a.rejects(udp.packet(200),/UDP timeout/);
  console.log("Loopback release and rehearsal lock passed");
  if(flag("stall")){
    const key=randomUUID(),secret=randomUUID();
    async function clock(){
      const challenge=randomUUID();
      const e=await api("playback/clock",{id:"probe",boot:"one"},200,
        {Authorization:key,"X-Offer":secret,"X-Challenge":challenge});
      if(e.pending)return null;
      a(timingSafeEqual(createHmac("sha256",secret).update(challenge+e.payload).digest(),Buffer.from(e.tag,"base64")));
      return JSON.parse(e.payload);
    }
    a.equal(await clock(),null);
    const [{handle}]=await api("playback/link");
    await api("playback/link",{handle,claim:true,output:"Program"});
    await edit("timeline",{name:"Concert"});
    await edit("track",{index:0,target:"1"});
    await edit("clip",{index:0,track:0,clip:{start:0,length:5,offset:0,
      keys:{intensity:[{time:0,value:0,curve:"Linear"},{time:5,value:100,curve:"Hold"}]}}});
    const clips=async()=>(await api()).show.timelines[0].tracks[0].clips;
    const [original]=await clips(),at=start=>[0,{...original,start}];
    const starts=async()=>(await clips()).map(c=>c.start);
    const batch=(remove,insert,status)=>edit("clipBatch",{index:0,remove,insert,status});
    await batch([],[at(5),at(10)]);
    a.deepEqual(await starts(),[0,5,10]);
    a.match(await batch([[0,2]],[at(1)],400),/overlaps another clip/);
    a.deepEqual(await starts(),[0,5,10]);
    await batch([[0,1],[0,2]],[]);a.deepEqual(await starts(),[0]);
    await edit("undo");a.deepEqual(await starts(),[0,5,10]);
    await edit("redo");a.deepEqual(await starts(),[0]);
    await edit("transport",{index:0,mode:"play"});
    await arm(true);
    await udp.packet(250);
    p.stdin.write("test-stall\n");
    await wait(()=>p.lines.some(l=>l.trim()==="desk locked"));
    let done=0;
    const readers=Array.from({length:4},()=>api().finally(()=>done++));
    const start=performance.now(),samples=[],gaps=[];
    while(performance.now()-start<900){
      const {packet,at}=await udp.receive(250),s=await clock();
      a(s.playing&&Math.abs(packet[126]/51-s.position)<.15);
      if(samples.length){
        next(samples.at(-1).packet,packet);
        gaps.push(at-samples.at(-1).at);
      }
      samples.push({packet,at,position:s.position});
    }
    a.equal(done,0);
    await wait(()=>p.lines.some(l=>l.trim()==="desk unlocked"));
    for(const r of await Promise.all(readers))a(r.armed);
    a(samples.length>=25&&samples.at(-1).packet[126]-samples[0].packet[126]>35);
    a(samples.at(-1).position-samples[0].position>.75);
    console.log("Frozen desk, four blocked readers:",samples.length,"frames, median/max ms",median(gaps),Math.max(...gaps));
    await arm(false);
  }else if(!flag("profile")){
    const definition=JSON.parse(fs.readFileSync("docs/example-fixture.json"));
    await edit("patch",{first:3,count:2,definition,mode:"RGB Pan",fixture:{label:"Synthetic",address:4,universe:2,profile:""}});
    const imported=await api();
    a.equal(imported.values[3].pan,25);a.equal(imported.show.patch.fixtures[4].address,9);
    const priorities=[0,200,...Array(510).fill(105)];
    await edit("lighting",{settings:{priority:105,disabled:[2],pap:{1:priorities}}});
    await edit("clockRate",{rate:"59.94 DF"});
    await edit("save",{name:"PAP"});await edit("open",{name:"PAP",backup:false,autosave:false});
    const state=await api();
    a.equal(state.show.frame_rate,"59.94 DF");a.deepEqual(state.lighting.pap[1],priorities);
    a.equal(state.values[3].pan,25);
    const stored=state.show.patch.definitions[imported.show.patch.fixtures[3].model];
    a.equal(stored.mode,"RGB Pan");a.equal(stored.definition.modes[1].parameters[3].ranges[0].name,"Left");
    await arm(true);
    const pap=await udp.packet();
    a.equal(pap[125],0xdd);a.deepEqual(pap.subarray(126),Buffer.from(priorities));
    prev=await udp.packet();next(pap,prev);a.equal(prev[125],0);
    for(let i=0;i<60;i++){
      const packet=await udp.packet();next(prev,packet);prev=packet;
      if(packet[125]===0xdd)break;
    }
    a.equal(prev[125],0xdd);a.deepEqual(prev.subarray(126),Buffer.from(priorities));
    const exit=once(p,"exit",{signal:AbortSignal.timeout(5000)});
    p.stdin.write("shutdown\n");
    for(let n=0;n<3;){
      const packet=await udp.packet();next(prev,packet);
      a.deepEqual(packet.subarray(22,38),prev.subarray(22,38));
      if(n||packet[112]){a(packet[112]===64&&packet[125]===0);n++;}
      prev=packet;
    }
    a.equal((await exit)[0],0);
    console.log("Priority refresh and armed shutdown passed");
  }
  if(flag("profile")){
    const wire=flag("wire"),seconds=flag("seconds")?Number(process.argv[process.argv.indexOf("--seconds")+1]):3;
    a(Number.isInteger(seconds)&&seconds>=3&&seconds<=120);
    await edit("sandbox",{enable:!wire});
    const universes=[1];
    for(let i=0;i<10;i++){
      universes.push(i+3);
      await edit("patch",{first:i?1+i*100:3,count:i?100:98,fixture:{label:"Synthetic",profile:"RGB",universe:i+3,address:1}});
      if(![0,4,9].includes(i))continue;
      const size=(i+1)*100;
      await edit("group",{id:1,members:"1 Thru "+size});
      if(!i){
        await timeline(edit,0,"Main","intensity",600);
        await timeline(edit,1,"Color","red",600);
        await timeline(edit,2,"Nested","blue",600);
        await edit("embed",{index:0,child:2,start:0,length:600});
        for(const index of [0,1])await edit("transport",{index,mode:"play"});
      }
      const samples=[],first=(await api()).timing;
      async function client(){
        for(let j=0;j<6;j++){
          const before=performance.now(),s=await api();
          a.equal(Object.keys(s.values).length,size);
          a.deepEqual(s.positions,s.show.timelines.map(t=>t.position));
          a.deepEqual(s.playing,[true,true,false]);
          a(s.sandbox===!wire&&s.armed===wire);
          for(const k of ["red","blue","intensity"])a(k in s.owners[size]);
          samples.push(performance.now()-before);
        }
      }
      const packets=wire&&frames(udp,universes,seconds);
      if(wire)await arm(true);
      const until=performance.now()+seconds*1000;
      do{
        const reads=Array.from({length:4},client);
        if(!samples.length)await edit("save",{name:"Synthetic"});
        await Promise.all(reads);
        if(!wire||seconds===3||performance.now()>=until)break;
        await sleep(50);
      }while(true);
      if(wire){
        await sleep(Math.max(0,until-performance.now()));
        await arm(false);
        await packets;
        await a.rejects(udp.packet(80),/UDP timeout/);
      }
      const last=(await api()).timing,d=k=>last[k]-first[k];
      a(d("ticks")>0);
      if(wire){
        const ticks=d("output_ticks");
        a(ticks>0&&d("missed_in_work")>=0&&d("missed_in_work")<=d("missed_periods"));
        console.log(size,"mean frame/UDP ms",d("eval_ms")/ticks,d("send_ms")/ticks,">=25ms frame/UDP",d("slow_eval"),d("slow_send"),
          "missed in work/after",d("missed_in_work"),d("missed_periods")-d("missed_in_work"),"peak work/wake ms",last.max_work_ms,last.max_wake_ms);
      }
      console.log(size,"fixtures median/max state ms",median(samples),Math.max(...samples),"late",d("late"),"peak lateness ms",last.max_lateness_ms,"missed periods",d("missed_periods"));
    }
  }
}).catch(e=>{console.error(e);process.exitCode=1;});
