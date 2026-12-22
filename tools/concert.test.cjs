// Synthetic WebM probes. TEST_MEDIA=sd, hd or fast enables long-GOP encoding.
// Each frame encodes its zero-based number in eight black and white bars.
const { chromium } = require("playwright-core"),
  { spawn } = require("node:child_process"),
  fs = require("node:fs"),
  assert = require("node:assert/strict"),
  path = require("node:path");
const root = require.main === module ? fs.mkdtempSync("target/concert-") : null,
  children = [];
async function launch(role, opts) {
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([k]) => !k.startsWith("PILOTAV_")),
  );
  const p = spawn("target/debug/pilotav-" + role, role === "show" ? ["--stdin-shutdown"] : [], {
    env: { ...env, PILOTAV_NO_BROWSER: "1", LOCALAPPDATA:path.resolve(root), XDG_STATE_HOME:path.resolve(root), ...opts },
    windowsHide: true,
    stdio: ["pipe", "pipe", "inherit"],
  });
  children.push(p);
  for await (const line of p.stdout.iterator({ destroyOnReturn: false })) {
    const match = line
      .toString()
      .match(
        role === "show"
          ? /http:\/\/127\.0\.0\.1:\d+/
          : /http:\/\/127\.0\.0\.1:\d+\/[a-f0-9-]+\//,
      );
    if (match) {
      p.stdout.resume();
      return match[0];
    }
  }
  throw Error("Failed startup");
}
const probes = {
  sd: {width:640,height:360,fps:30,gop:60,codec:"vp8"},
  hd: {width:1280,height:720,fps:24,gop:48,codec:"vp09.00.31.08"},
  fast: {width:854,height:480,fps:60,gop:30,codec:"vp8"},
};
const probe = probes[process.env.TEST_MEDIA];
const fps = probe?.fps || 30;
async function movie(page) {
  const frames = await page.evaluate(async probe => {
    if (probe) {
      const {width,height,fps,gop,codec} = probe;
      const c = document.createElement("canvas");
      c.width=width; c.height=height;
      const g = c.getContext("2d"), chunks=[];
      let error;
      const encoder = new VideoEncoder({
        output(chunk) {
          const buffer = new Uint8Array(chunk.byteLength);
          chunk.copyTo(buffer);
          let text = "";
          for (let i=0;i<buffer.length;i+=8192)
            text+=String.fromCharCode(...buffer.subarray(i,i+8192));
          chunks.push({data:btoa(text),key:chunk.type==="key",timestamp:chunk.timestamp});
        },
        error(e){error=e;}
      });
      encoder.configure({width,height,codec,framerate:fps,bitrate:2000000,latencyMode:"realtime"});
      for(let n=0;n<fps*8;n++){
        if (error) throw error;
        for (let bit=0;bit<8;bit++) {
          g.fillStyle=n & (1<<bit) ? "white":"black";
          g.fillRect(width*bit/8,0,width/8+1,height);
        }
        g.fillStyle="orange";
        g.fillRect((n*17)%width,0,60,height/4);
        const frame = new VideoFrame(c,{timestamp:Math.round(n*1e6/fps)});
        encoder.encode(frame,{keyFrame:n%gop===0});
        frame.close();
        while (encoder.encodeQueueSize>3) await new Promise(r=>setTimeout(r,2));
      }
      await encoder.flush();
      encoder.close();
      if (error) throw error;
      return chunks;
    }
    const c = document.createElement("canvas");
    c.width = 160;
    c.height = 90;
    const g = c.getContext("2d");
    return Array.from({length: 240}, (_, n) => {
      for (let bit = 0; bit < 8; bit++) {
        g.fillStyle = n & (1 << bit) ? "white" : "black";
        g.fillRect(20 * bit, 0, 20, 90);
      }
      return c.toDataURL("image/webp", .95).split(",")[1];
    });
  },probe);
  assert.equal(frames.length,fps*8);
  const hex = s => Buffer.from(s, "hex");
  const bytes = (...items) => Buffer.concat(items);
  const u32 = n => {const b=Buffer.alloc(4); b.writeUInt32BE(n); return b};
  function el(tag, ...data) {
    const payload=bytes(...data);
    return bytes(hex(tag), u32(0x10000000 + payload.length), payload);
  }
  const header=el("1a45dfa3",el("4282",Buffer.from("webm")),el("4287",hex("02")),el("4285",hex("02")));
  const duration=Buffer.alloc(8);
  duration.writeDoubleBE(8000);
  const info=el("1549a966", el("2ad7b1",u32(1000000)), el("4489",duration),
    el("4d80",Buffer.from("PilotAV")),el("5741",Buffer.from("PilotAV")));
  const tracks=el("1654ae6b",el("ae",el("d7",hex("01")),el("73c5",hex("01")),
    el("83",hex("01")),el("86",Buffer.from(probe?.codec.startsWith("vp09")?"V_VP9":"V_VP8")),el("23e383",u32(Math.round(1e9/fps))),
    el("e0",el("b0",u32(probe?.width||160)),el("ba",u32(probe?.height||90)))));
  const blocks = frames.map((src,i) => {
    if (probe) {
      assert.equal(src.timestamp,Math.round(i*1e6/fps));
      if (!(i%probe.gop)) assert.ok(src.key);
      return el("a3",hex("81"),u32(Math.round(i*1000/fps)).subarray(2),
        hex(src.key?"80":"00"),Buffer.from(src.data,"base64"));
    }
    const image=Buffer.from(src,"base64");
    const chunk=image.indexOf("VP8 ");
    assert.ok(chunk>0);
    const vp8=image.subarray(chunk+8,chunk+8+image.readUInt32LE(chunk+4));
    return el("a3",hex("81"),u32(Math.round(i*1000/30)).subarray(2),hex("80"),vp8);
  });
  return bytes(header,el("18538067",info,tracks,el("1f43b675",el("e7",hex("00")),...blocks)));
}

async function run() {
  const browser=await chromium.launch({channel:process.env.TEST_BROWSER || "msedge",
    headless:true,args:["--mute-audio","--autoplay-policy=no-user-gesture-required"]});
  const receiver = require("node:dgram").createSocket("udp4");
  const levels = [];
  receiver.on("message", packet => {
    if (packet.length === 638 && !packet[112] && packet[125] === 0)
      levels.push({ms:performance.now(),level:packet[126],seq:packet[111]});
  });
  try {
    if (!process.env.TEST_EDITOR_ONLY) await new Promise((resolve,reject)=>{
      receiver.once("error",reject);
      receiver.bind(5568,"127.0.0.1",resolve);
    });
    fs.writeFileSync(path.join(root,"obs-devices.json"), JSON.stringify([
      {name:"OBS East",address:"127.0.0.1:0"}, {name:"OBS West",address:"127.0.0.2:0"}
    ]));
    const base=await launch("show",{PILOTAV_BIND:"127.0.0.1:0",PILOTAV_DATA:root,
      PILOTAV_OPERATOR:"operator-test",PILOTAV_DEST:"127.0.0.1",PILOTAV_INTERFACE:"127.0.0.1",PILOTAV_OBS_ADDR:"127.0.0.1:0"});
    let token="";
    async function api(route, body) {
      const binary=Buffer.isBuffer(body);
      const res=await fetch(base+"/"+route,{method:body?"POST":"GET",
        headers:{Authorization:token,"Content-Type":binary?"video/webm":"application/json"},
        body:binary?body:JSON.stringify(body),signal:AbortSignal.timeout(5000)});
      if (!res.ok) throw Error(route+" "+await res.text());
      return res.json();
    }
    async function edit(op, options) {
      await api("action",{rev:(await api("state")).rev, action:{op,index:0,...options}});
    }
    token=(await api("login",{user:"operator",password:"operator-test"})).token;
    const page=await browser.newPage();
    page.setDefaultTimeout(10000);
    if (probe) {
      console.log("Encoding",probe);
      await page.goto(base);
    }
    const media=await api("media?name=frames.webm&duration=8",await movie(page));
    await edit("patch",{first:1,count:1,fixture:{label:"Test",profile:"Dimmer",address:1,universe:1}});
    await edit("timeline",{name:"Concert"});
    await edit("track",{target:"1"});
    await edit("clip",{track:0,clip:{start:0,length:8,offset:0,keys:{intensity:[
      {time:0,value:0,curve:"Linear"},{time:8,value:100,curve:"Hold"}]}}});
    if (process.env.TEST_EDITOR || process.env.TEST_EDITOR_ONLY) {
      await edit("clip",{track:0,clip:{start:8,length:2,offset:0,
        keys:{intensity:[{time:0,value:20,curve:"Linear"},{time:.4,value:30,curve:"Hold"},
          {time:.9,value:50,curve:"Linear"}]}}});
      const desk=await browser.newPage({viewport:{width:1440,height:900}});
      desk.on("pageerror", e=>console.error(e));
      desk.setDefaultTimeout(6000);
      await desk.addInitScript(t=>sessionStorage.pilotav=t,token);
      await desk.goto(base+"/#Timeline");
      const clips=desk.locator(".trackLane button[data-clip]");
      const control = desk.locator("#timelineControl");
      await desk.waitForFunction(() => document.querySelector("#timelineControl").disabled === false);
      assert.equal(await control.textContent(), "Capture");
      await edit("transport", {mode:"seek",position:4});
      await desk.waitForFunction(() => state.positions[0] === 4);
      await control.click();
      await desk.waitForFunction(() => document.querySelector("#transportState").textContent === "Captured");
      assert.equal(await control.textContent(), "Release");
      const captured = await api("state");
      assert.equal(captured.playing[0],false);
      assert.equal(captured.values[1].intensity,50);
      await control.click();
      await desk.waitForFunction(() => state.preview === null && state.transport[0] === "Released");
      assert.equal((await api("state")).positions[0],4);
      await desk.click('[data-mode="play"]');
      await desk.waitForFunction(() => state.playing[0]);
      await desk.click('[data-mode="pause"]');
      await desk.waitForFunction(() => state.transport[0] === "Holding");
      assert.equal(await control.textContent(),"Release");
      await control.click();
      await desk.waitForFunction(() => state.transport[0] === "Released");
      await control.click();
      await desk.waitForFunction(() => state.preview === "Concert");
      await desk.click('[data-mode="stop"]');
      await desk.waitForFunction(() => !state.preview && state.positions[0] === 0);
      console.log("Capture, release, paused recapture and stop passed");
      assert.equal(await desk.locator("#arm,#releaseAll,#rehearsal").count(), 0);
      await desk.click("#outputToggle");
      await desk.getByText("No claimed engines", {exact:true}).waitFor();
      assert.ok(await desk.isHidden("#obsOutputs"));
      await desk.click("#lightOutput");
      await desk.waitForFunction(() => state.armed && !busy);
      assert.equal(await desk.isVisible("#question"), false);
      assert.ok(await desk.isChecked("#lightOutput"));
      await desk.click("#lightOutput");
      await desk.waitForFunction(() => !state.armed && !busy);
      assert.equal(await desk.isChecked("#lightOutput"), false);
      assert.equal((await api("state")).armed, false);
      await desk.keyboard.press("Escape");
      await desk.click('[data-mode="play"]');
      await desk.waitForFunction(() => state.playing[0]);
      await edit("stopLighting", {});
      const stopped = await api("state");
      assert.ok(stopped.playing[0] && !stopped.armed);
      await desk.waitForFunction(rev => state.rev >= rev, stopped.rev);
      await desk.click('[data-mode="stop"]');
      await desk.waitForFunction(() => !state.playing[0] && state.positions[0] === 0);
      const engines = ["Front", "Rear"].map(name => ({
        name, handle:name, claimed:true, online:true, report:{boot:"test"},
        active:true, config:{outputs:[{enabled:true}]}, startTicket:"start-"+name,
      }));
      const requests = [];
      await desk.route("**/playback/link", async route => {
        if (route.request().method() === "POST") {
          const action = route.request().postDataJSON();
          requests.push(action);
          engines.find(d => d.handle === action.handle).active = action.run;
        }
        await route.fulfill({json:engines});
      });
      await desk.click("#outputToggle");
      await desk.getByRole("checkbox",{name:/Front/}).click();
      await desk.waitForSelector("#playbackOutputs input:not(:checked)");
      assert.ok(await desk.getByRole("checkbox",{name:/Rear/}).isChecked());
      await desk.getByRole("checkbox",{name:/Front/}).click();
      const started = desk.waitForResponse(r => r.url().endsWith("/playback/link") && r.request().method() === "POST");
      await desk.click('#question button[value="ok"]');
      await started;
      if (!(await desk.isVisible("#outputMenu"))) await desk.click("#outputToggle");
      await desk.waitForFunction(() => document.querySelectorAll("#playbackOutputs input:checked").length === 2);
      assert.deepEqual(requests, [false,true].map(run => ({handle:"Front",run,startTicket:"start-Front"})));
      await desk.keyboard.press("Escape");
      await desk.unroute("**/playback/link");
      await edit("obsTrack", {track:{start:0,clips:[{start:0,scene:"Intro"}]}});
      await desk.click("#outputToggle");
      await desk.waitForSelector("#obsOutputs input");
      assert.equal(await desk.locator("#obsOutputs input").count(),2);
      for (const i of [1,0]) {
        if (await desk.isHidden("#outputMenu")) await desk.click("#outputToggle");
        await desk.locator("#obsOutputs input").nth(i).click();
        await desk.click('#question button[value="ok"]');
        await desk.waitForFunction(i => state.obsDevices[i].timeline === "Concert" && !busy, i);
      }
      if (await desk.isHidden("#outputMenu")) await desk.click("#outputToggle");
      await desk.locator("#obsOutputs input").first().click();
      await desk.waitForFunction(() => !busy && !state.obsDevices[0].timeline);
      assert.equal((await api("state")).obsDevices[1].timeline,"Concert");
      await edit("obsTrack", {track:null});
      await desk.waitForFunction(() => !state.obsDevices[1].timeline && document.querySelector("#obsOutputs").hidden);
      await desk.keyboard.press("Escape");
      console.log("OBS visibility and independent devices passed");
      console.log("Outputs menu, one-click lighting, isolated Playback and transport independence passed");
      await clips.first().click();
      await clips.nth(1).click({modifiers:["Control"]});
      assert.equal(await desk.locator(".trackLane .picked").count(),2);
      await desk.keyboard.press("Control+c");
      await desk.keyboard.press("Delete");
      await desk.waitForFunction(()=>!document.querySelector(".trackLane button[data-clip]"));
      await desk.keyboard.press("Control+v");
      await clips.nth(1).waitFor();
      await desk.fill("#findTrack","unmatched");
      assert.equal(await clips.count(),0);
      await desk.fill("#findTrack","Test");
      await clips.nth(1).waitFor();
      await clips.nth(1).click();
      await desk.click("#blindClip");
      await desk.fill("#blindLevel","42");
      await desk.click("#blindTimelineForm .primary");
      await desk.click("#blindUndo");
      assert.equal(await desk.inputValue("#blindLevel"),"20");
      await desk.click("#blindRedo");
      const stored=async()=> (await api("state")).show.timelines[0].tracks[0].clips[1].keys.intensity[0].value;
      assert.equal(await stored(),20);
      await edit("preview",{});
      await desk.waitForFunction(()=>state.preview==="Concert");
      await desk.click("#blindStore");
      await desk.waitForFunction(()=>document.querySelector("#blindFeedback").textContent.includes("Release"));
      assert.equal(await stored(),20);
      await edit("preview",{index:null});
      await desk.waitForFunction(()=>!state.preview);
      await desk.click("#blindStore");
      await desk.waitForSelector("#blindTimeline",{state:"hidden"});
      assert.equal(await stored(),42);
      console.log("Blind draft, undo, redo, preview fence and released store passed");
      await desk.click("#compactTracks");
      await desk.click(".trackLane .caret");
      const points=desk.locator('.sub[data-param="intensity"] svg[data-clip="1"] circle[data-key]');
      await points.nth(1).click({modifiers:["Control"]});
      await points.nth(2).click({modifiers:["Shift"]});
      assert.equal(await desk.locator("circle.keySelected").count(),2);
      await desk.keyboard.press("ArrowUp");
      await desk.waitForFunction(()=>state.show.timelines[0].tracks[0].clips[1].keys.intensity[1].value===31 && !busy);
      await desk.waitForFunction(()=>document.querySelectorAll("circle.keySelected").length===2);
      await desk.keyboard.down("Control");
      await desk.keyboard.press("c");
      const dest=desk.locator('.sub[data-param="intensity"] svg[data-clip="0"]');
      await dest.hover();
      await desk.waitForSelector(".keyGhost rect");
      await desk.keyboard.press("v");
      await desk.keyboard.up("Control");
      await desk.waitForFunction(()=>state.show.timelines[0].tracks[0].clips[0].keys.intensity.length===4 && !busy);
      await desk.click("#undo");
      await desk.waitForFunction(()=>state.show.timelines[0].tracks[0].clips[0].keys.intensity.length===2 && !busy);
      console.log("Graph selection, nudge, preview, range paste and undo passed");
      await desk.selectOption("#clockRate","29.97 DF");
      await desk.waitForFunction(()=>state.show.frame_rate==="29.97 DF" && !busy);
      await desk.click("#nextFrame");
      await desk.waitForFunction(()=>state.positions[0]>0 && !busy);
      assert.ok(Math.abs((await api("state")).positions[0]-1001/30000)<1e-10);
      await desk.click("#prevFrame");
      await desk.waitForFunction(()=>state.positions[0]===0 && !busy);
      await edit("save",{name:"Clock"});
      await edit("clockRate",{rate:"24"});
      await edit("open",{name:"Clock",backup:false,autosave:false});
      assert.equal((await api("state")).show.frame_rate,"29.97 DF");
      await desk.waitForFunction(()=>state.name==="Clock" && state.show.frame_rate==="29.97 DF" && !busy);
      await desk.selectOption("#clockRate","30");
      await desk.waitForFunction(()=>!state.show.frame_rate && !busy);
      console.log("Rate change and fractional frame stepping passed");
      await desk.close();
      if (process.env.TEST_EDITOR_ONLY) return;
      await edit("clip",{track:0,remove:1,clip:null});
      console.log("Multi-clip copy/delete/paste and track filtering passed");
    }
    await edit("media",{clip:{hash:media.hash,name:media.name,output:"Program",start:0,
      offset:0,length:8,volume:0,opacity:1,fade_in:0,fade_out:0,audio_only:false}});
    const local=await launch("playback",{PILOTAV_CACHE:root+"/cache",PILOTAV_PLAYBACK_PORT:"0",
      PILOTAV_SHOW:new URL(base).host,PILOTAV_PLAYER_NAME:"Probe"});
    await page.goto(local);
    async function device() {return (await api("playback/link"))[0]}
    for(let i=0; i<50 && !(await device()); i++) await page.waitForTimeout(100);
    const {handle,config}=await device();
    config.outputs[0].volume=0;
    await api("playback/link",{handle,claim:true,output:"Program",config});
    await page.waitForFunction(()=>data?.clock?.clips?.[0]?.ready);
    await api("playback/link",{handle,run:true,startTicket:(await device()).startTicket});
    await edit("stopLighting", {});
    assert.equal((await api("state")).playbackActive, 1);
    await page.evaluate(()=>{
      window.readBars=()=>{
        let n=0;
        for(let b=0;b<8;b++){
          if(ctx.getImageData((b+.5)*canvas.width/8,canvas.height/2,1,1).data[0]>127) n|=1<<b;
        }
        return n;
      };
    });
    await edit("preview",{});
    for (const frame of [30,31,32,190,191,15,16,17,120]) {
      const position=frame/30;
      await edit("timecode",{frame});
      const expected = Math.floor(position*fps+1e-6)%256;
      await page.waitForFunction(n=>window.readBars()===n,expected,{timeout:3000}).catch(async err=>{
        console.error("Requested",expected,"decoded",await page.evaluate(()=>[window.readBars(),report.frame,report.cursor]));
        throw err;
      });
      const state=await api("state");
      assert.equal(state.dmx["1"][0],Math.round(position*255/8));
    }
    await edit("arm",{enable:true});
    await edit("transport",{mode:"play"});
    await page.waitForFunction(()=>report.target>4.2);
    const unroll = (bars,target) => bars + 256*Math.round((target*fps-bars)/256);
    const locked=new Promise((resolve,reject)=>{
      const timeout=setTimeout(()=>reject(Error("Desk stall hook unavailable")),2000);
      children[0].stdout.on("data",chunk=>{
        if (chunk.toString().includes("desk locked")) {
          clearTimeout(timeout);
          resolve();
        }
      });
    });
    children[0].stdin.write("test-stall\n");
    await locked;
    const first=levels.length;
    const initial=await page.evaluate(()=>[window.readBars(),data.clock.position]);
    const errors=[], wireOffsets=[];
    const start=performance.now();
    while(performance.now()-start<850){
      await page.waitForTimeout(30);
      const before=performance.now();
      const [bars,target]=await page.evaluate(()=>[window.readBars(),report.target]);
      const middle=(before+performance.now())/2;
      const packet=levels.findLast(x=>x.ms<=middle);
      assert.ok(packet);
      errors.push(unroll(bars,target)-Math.floor(target*fps));
      wireOffsets.push((unroll(bars,target)/fps-packet.level*8/255)*30);
    }
    const packets=levels.slice(first);
    assert.ok(packets.length>=25);
    for(let i=1;i<packets.length;i++) assert.equal(packets[i].seq,(packets[i-1].seq+1)%256);
    console.log("Decoded minus latest DMX in 30 Hz frames (min/max)", Math.min(...wireOffsets).toFixed(2),Math.max(...wireOffsets).toFixed(2));
    assert.ok(wireOffsets.every(x=>Math.abs(x)<5),"Lighting and decoded video diverged by at least 5 frames");
    if(process.env.TRACE_TIMING) console.log(await page.evaluate(()=>[report,window.readBars(),performance.now()-stamp,data.age]));
    const final=await page.evaluate(()=>[window.readBars(),data.clock.position]);
    console.log("During desk stall, decoded frame and clock",initial,final);
    assert.ok(unroll(final[0],final[1])-unroll(initial[0],initial[1])>=fps*.55 && final[1]-initial[1]>.55);
    assert.ok(errors.every(Number.isFinite));
    console.log("Nine paused frame seeks passed. Playing offset in frames (min/max)",Math.min(...errors),Math.max(...errors));
    await page.evaluate(()=>{
      window.seeks = 0;
      for(const video of layers.values()) video.addEventListener("seeking",()=>window.seeks++);
    });
    const live = await api("state");
    await edit("transport",{mode:"seek",position:live.positions[0]-.08});
    await page.waitForFunction(()=>window.seeks>0,null,{timeout:1500});
    await page.waitForFunction(()=>!Array.from(layers.values()).some(v=>v.seeking));
    console.log("Small playing seek reached the decoder");
    await edit("transport",{mode:"pause"});
    const paused=await api("state");
    await page.waitForFunction(t=>!data.clock.playing && data.clock.position===t,paused.positions[0]);
    await page.waitForFunction(t=>Array.from(layers.values()).some(v=>
      v.paused && !v.seeking && Math.abs(v.currentTime-t)<.001) &&
      Math.abs(report.target-t)<.001,paused.positions[0]);
    const held=await page.evaluate(()=>window.readBars());
    await page.waitForTimeout(250);
    assert.equal(await page.evaluate(()=>window.readBars()),held);
    await edit("transport",{mode:"play"});
    await page.waitForFunction(n=>window.readBars()!==n,held);
    await edit("markers",{markers:[
      {time:6,number:1,name:"Repeat",pause:false,repeat:true},
      {time:7,number:2,name:"Exit",pause:true,repeat:false}
    ]});
    await edit("transport",{mode:"seek",position:6.3});
    await page.waitForFunction(()=>data.clock.boundary?.[0]===7 &&
      data.clock.boundary[1]===6 && report.position>6.75);
    await page.waitForFunction(()=>report.position>=6 && report.position<6.4 && report.active===1);
    assert.ok((await api("state")).playing[0]);
    console.log("Main clock repeat crossed the signed Playback schedule");
    await edit("sandbox",{enable:true});
    await page.waitForFunction(()=>!running && !layers.size);
    console.log("Pause and rehearsal release passed");
  } finally {
    if (!process.env.TEST_EDITOR_ONLY) receiver.close();
    await browser.close();
    await Promise.all(children.map(child=>new Promise(resolve=>{
      if(child.exitCode!==null || child.signalCode!==null) return resolve();
      child.once("exit",resolve);
      child.kill();
    })));
    fs.rmSync(root,{recursive:true,force:true,maxRetries:5});
  }
}
module.exports = {movie, fps};
if (require.main === module) run().catch(e=>{console.error(e);process.exitCode=1});
