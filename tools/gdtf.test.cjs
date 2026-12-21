// No fixture package dependency. Construct a single DEFLATE member with its CRC.
const {isolated,assert:a,stop,fs,path}=require("./harness.cjs");
const {crc32,deflateRawSync}=require("node:zlib");
function archive(xml){
  const data=Buffer.from(xml), bytes=deflateRawSync(data), name=Buffer.from("description.xml");
  const local=Buffer.alloc(30), cd=Buffer.alloc(46), end=Buffer.alloc(22);
  local.writeUInt32LE(0x04034b50);local.writeUInt16LE(20,4);
  local.writeUInt16LE(8,8);local.writeUInt32LE(crc32(data),14);
  local.writeUInt32LE(bytes.length,18);local.writeUInt32LE(data.length,22);
  local.writeUInt16LE(name.length,26);
  cd.writeUInt32LE(0x02014b50);cd.writeUInt16LE(20,4);local.copy(cd,6,4);
  end.writeUInt32LE(0x06054b50);end.writeUInt16LE(1,8);end.writeUInt16LE(1,10);
  end.writeUInt32LE(cd.length+name.length,12);
  end.writeUInt32LE(local.length+name.length+bytes.length,16);
  return Buffer.concat([local,name,bytes,cd,name,end]);
}
function profile(model){
  const ch=(name,offset,extra="")=>'<DMXChannel Geometry="Head" Offset="'+offset+'"><LogicalChannel Attribute="'+name+'"><ChannelFunction Attribute="'+name+'" '+extra+'/></LogicalChannel></DMXChannel>';
  const mode=(name,body)=>'<DMXMode Name="'+name+'"><DMXChannels>'+body+'</DMXChannels></DMXMode>';
  return archive('<GDTF DataVersion="1.2"><FixtureType Manufacturer="Rehearsal" Name="'+model+'"><DMXModes>'+
    mode("Dimmer",ch("Dimmer",1))+mode("Motion",ch("Pan","1,3",'PhysicalFrom="-270" PhysicalTo="270" Default="4660/2"')+ch("Dimmer",2))+
    mode("Unsafe",ch("Reset",1))+'</DMXModes></FixtureType></GDTF>');
}
isolated(async({show,dir})=>{
  let {p,api,login,edit,base}=await show();
  const bytes=profile("Beam");
  await api("fixtures",bytes,401);await login("viewer");await api("fixtures",bytes,403);
  const token=await login();
  await api("fixtures",Buffer.from("broken"),400);
  for(const xml of ['<!DOCTYPE GDTF><GDTF/>','<GDTF>',' '.repeat(4*1024*1024+1)])
    await api("fixtures",archive(xml),400);
  const damaged=Buffer.from(bytes);
  damaged[45]^=0xff;
  await api("fixtures",damaged,400);
  a.deepEqual(await api("fixtures"),[]);
  const first=await api("fixtures",bytes);
  a.equal(first.definition.modes.length,2);a.match(first.warnings[0],/Reset/);
  await api("fixtures",bytes);a.equal((await api("fixtures")).length,1);
  const file={name:"Beam.gdtf",mimeType:"application/octet-stream",buffer:bytes};
  if(process.argv.includes("--browser")){
    const browser=await require("playwright-core").chromium.launch({channel:process.env.TEST_BROWSER||"msedge",headless:true,args:["--mute-audio"]});
    try{
      const desk=await browser.newPage();
      desk.setDefaultTimeout(9000);
      desk.on("pageerror",console.error);
      await desk.addInitScript(t=>sessionStorage.pilotav=t,token);
      await desk.goto(base);
      await desk.click("#addPatch summary");
      await desk.setInputFiles("#definitionFile",[file,{...file,name:"Mover.gdtf",buffer:profile("Mover")}]);
      await desk.waitForFunction(()=>document.querySelector("#fixtureModel").options.length===3 && !importing);
      await desk.evaluate(arr=>{
        const transfer=new DataTransfer();
        transfer.items.add(new File([new Uint8Array(arr)],"Wash.gdtf"));
        document.querySelector("#fixtureDrop").dispatchEvent(new DragEvent("drop",{dataTransfer:transfer}));
      },Array.from(profile("Wash")));
      await desk.waitForFunction(()=>document.querySelector("#fixtureModel").options.length===4 && !importing);
      await desk.selectOption("#fixtureMaker","Rehearsal");
      await desk.selectOption("#fixtureModel",first.id);
      await desk.waitForFunction(()=>!importing && fixtureDefinition?.model==="Beam");
      await desk.selectOption("#definitionMode","Motion");
      a.match(await desk.innerText("#fixtureMap"),/3 DMX slots/);
      await desk.click("#patch .primary");
      await desk.waitForFunction(()=>state.show.patch.fixtures["1"]);
      console.log("Upload, drag/drop, library filter, preview and browser patch passed");
    }finally{await browser.close();}
  }else{
    await edit("patch",{first:1,count:1,fixture:{profile:"",label:"Test",universe:1,address:1},mode:"Motion",definition:first.definition});
  }
  a.deepEqual((await api()).dmx[1].slice(0,3),[18,0,52]);
  await edit("save",{name:"Native"});
  await stop(p);
  ({api,login,edit}=await show());await login();
  a.deepEqual(await api("fixtures?id="+first.id),first.definition);
  fs.renameSync(path.join(dir,"fixtures"),path.join(dir,"unavailable"));
  await edit("open",{name:"Native",backup:false});
  const state=await api();
  a.deepEqual(Object.values(state.show.patch.definitions)[0].definition,first.definition);
  a.deepEqual(state.dmx[1].slice(0,3),[18,0,52]);a(!state.armed);
  console.log("Native import, access checks, split slots, persistence and portable restore passed");
}).catch(e=>{console.error(e);process.exitCode=1;});
