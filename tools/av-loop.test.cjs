// Headless loopback only. Decode a ramp on the audio bus and read frame
// numbers from the renderer canvas. No system audio capture or device output.
const {chromium} = require("playwright-core");
const fs = require("node:fs");
const http = require("node:http");
const assert = require("node:assert/strict");
process.env.TEST_MEDIA = "sd";
const {movie,fps} = require("./concert.test.cjs");
const seconds = Number(process.argv[2] || 60);
const rate = 48000;
function ramp() {
  const data=Buffer.alloc(44+8*rate*2);
  data.write("RIFF"); data.writeUInt32LE(data.length-8,4);
  data.write("WAVEfmt ",8); data.writeUInt32LE(16,16);
  data.writeUInt16LE(1,20); data.writeUInt16LE(1,22);
  data.writeUInt32LE(rate,24); data.writeUInt32LE(rate*2,28);
  data.writeUInt16LE(2,32); data.writeUInt16LE(16,34);
  data.write("data",36); data.writeUInt32LE(data.length-44,40);
  for(let i=0;i<rate*8;i++) {
    // Six cycles in 256 samples. RMS maps linearly to position in seconds.
    const value=(.1+.1*i/rate)*Math.sin(2*Math.PI*6*i/256);
    data.writeInt16LE(Math.round(value*32767),44+i*2);
  }
  return data;
}
async function run(){
  const browser=await chromium.launch({channel:process.env.TEST_BROWSER||"msedge",
    headless:true,args:["--mute-audio","--autoplay-policy=no-user-gesture-required"]});
  const wav=ramp();
  let webm,start,prior=-1;
  const html=fs.readFileSync("playback/web/index.html");
  const server=http.createServer((req,res)=>{
    req.resume();
    if(req.url==="/encode") return res.end("ready");
    if(req.url==="/") {
      res.setHeader("Content-Type","text/html");
      return res.end(html);
    }
    if(req.url==="/clock"){
      const at=(performance.now()-start)/1000;
      const clips=["sound","image"].map((hash,i)=>({
        start:0,from:0,until:8,ready:true,clip:{hash,name:hash,offset:0,length:8,
          audio_only:!i,opacity:1,volume:i?0:1}
      }));
      return res.end(JSON.stringify({active:true,age:0,grace:1,native_audio:false,
        channel:{width:640,height:360,mode:"window",fps:30,audio:"default",volume:100},
        clock:{playing:true,position:at%8,jump:0,boundary:[8,0],turn:Math.floor(at/8),clips}}));
    }
    const audio=req.url==="/file/sound";
    if(!audio && req.url!=="/file/image"){res.writeHead(404);return res.end();}
    const data=audio?wav:webm;
    const offset=Number(req.headers.range?.match(/bytes=(\d+)/)?.[1]||0);
    res.writeHead(206,{"Content-Range":`bytes ${offset}-${data.length-1}/${data.length}`,
      "Accept-Ranges":"bytes","Content-Length":data.length-offset,
      "Content-Type":audio?"audio/wav":"video/webm"});
    res.end(data.subarray(offset));
  });
  try{
    await new Promise(resolve=>server.listen(0,"127.0.0.1",resolve));
    const base="http://127.0.0.1:"+server.address().port;
    const page=await browser.newPage();
    await page.goto(base+"/encode");
    webm=await movie(page);
    start=performance.now();
    await page.goto(base);
    await page.waitForFunction(()=>layers.size===2 && report.active===2);
    await page.evaluate(async ()=>{
      let attached;
      const seen=new WeakMap();
      const context=new AudioContext({sampleRate:48000});
      const meter=context.createAnalyser();
      meter.fftSize=256;
      const silent=context.createGain();
      silent.gain.value=0;
      meter.connect(silent).connect(context.destination);
      await context.resume();
      const buf=new Float32Array(256);
      window.measure=()=>{
        const audio=layers.get("0-sound");
        if (audio && audio!==attached) {
          if(attached) seen.get(attached).disconnect();
          if(!seen.has(audio)) seen.set(audio,context.createMediaElementSource(audio));
          seen.get(audio).connect(meter);
          attached=audio;
        }
        meter.getFloatTimeDomainData(buf);
        const rms=Math.sqrt(buf.reduce((s,v)=>s+v*v,0)/buf.length);
        let n=0;
        for(let b=0;b<8;b++) if(ctx.getImageData(40+80*b,180,1,1).data[0]>127)n|=1<<b;
        return [data.clock.turn,report.position,n,10*rms*Math.SQRT2-1,report.active,audio?.currentTime,layers.size];
      };
    });
    let samples=[], cycles=0, missed=0, boundary=0, blank=0, removed=0;
    while(performance.now()-start<seconds*1000){
      await page.waitForTimeout(125);
      const [loop,target,frame,audio,active,clock,count]=await page.evaluate(()=>window.measure());
      if(loop!==prior){
        if(prior>=0) cycles++;
        prior=loop;
        if(!(loop%10)) console.log("Loop",loop,"samples",samples.length,"unavailable",missed);
      }
      if(process.env.TRACE_TIMING && target%1<.15) console.log({target,frame,audio,active,clock});
      if(count!==2) removed++;
      if(target<.5||target>7.9) {
        boundary++;
        if(active!==2 || audio<0) blank++;
        continue;
      }
      if(active!==2 || audio<0){missed++;continue;}
      samples.push((audio-frame/fps)*1000);
    }
    samples.sort((a,b)=>a-b);
    const median=samples[Math.floor(samples.length/2)];
    const abs=samples.map(Math.abs).sort((a,b)=>a-b);
    console.log({cycles,samples:samples.length,boundary,blank,removed,missed,median,p95:abs[Math.floor(.95*abs.length)],max:abs.at(-1)});
    assert.equal(removed,0,"A looping layer was discarded");
    assert.ok(cycles>=Math.floor(seconds/8)-1 && samples.length>seconds*3);
    assert.ok(missed < samples.length*.02 && abs[Math.floor(.95*abs.length)]<150);
  } finally {
    await browser.close();
    server.close();
  }
}
run().catch(e=>{console.error(e);process.exitCode=1});
