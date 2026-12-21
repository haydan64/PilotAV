// Exercise the actual renderer with a known stereo signal and no sound hardware.
// Requires ws and Chrome. Avoid instrumenting the 8 MB POSTs via DevTools.
const { spawn } = require("node:child_process");
const path = require("node:path");
const {setTimeout: sleep} = require("node:timers/promises");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const rate = process.argv.includes("--96k") ? 96000 : 48000;
const wav = Buffer.alloc(44 + 48000 * 4 * 8);
wav.write("RIFF");
wav.writeUInt32LE(wav.length - 8, 4);
wav.write("WAVEfmt ", 8);
wav.writeUInt32LE(16, 16);
wav.writeUInt16LE(1, 20);
wav.writeUInt16LE(2, 22);
wav.writeUInt32LE(48000, 24);
wav.writeUInt32LE(192000, 28);
wav.writeUInt16LE(4, 32);
wav.writeUInt16LE(16, 34);
wav.write("data", 36);
wav.writeUInt32LE(wav.length - 44, 40);
for (let i=44;i<wav.length;i+=4) {
  wav.writeInt16LE(16000, i);
  wav.writeInt16LE(-8000, i+2);
}
(async () => {
  const server = require("node:http").createServer();
  const profile = fs.mkdtempSync(path.resolve("target/audio-profile-"));
  let browser;
  try {
    let stall, report;
    const arrivals = [];
    const packets = [];
    const ws = new (require("ws").WebSocketServer)({server, path:"/pcm"});
    ws.on("connection", client => client.on("message", packet => {arrivals.push(Date.now()); packets.push(packet)}));
    let frames = 0;
    let start;
    let playing = true;

    server.on("request", (req, res) => {
      const path = req.url;
      if (path === "/") {
        start=Date.now();
        res.setHeader("Content-Type","text/html");
        return res.end(fs.readFileSync("playback/web/index.html","utf8") + `
          <script>
            setTimeout(() => {
              const t = Date.now();
              while (Date.now() - t < 240) {}
              fetch("/stall/" + t);
            }, 2100);
          </script>`);
      }
      if (path.startsWith("/stall/")) {
        stall = Number(path.split("/")[2]);
        return res.end();
      }
      if (path === "/clock") {
        if (!playing) start = Date.now() - 2000;
        let body = "";
        req.on("data", b => body += b);
        req.on("end", () => report = JSON.parse(body));
        return res.end(JSON.stringify({
        active:true, native_audio:true, audio_rate:rate, age:0, grace:3, sink:"camera",
        channel:{mode:"camera",width:1920,height:1080,fps:30,audio:"device:3:Loopback",volume:50},
        clock:{playing,position:(Date.now()-start)/1000,clips:[
          {from:0,until:8,start:0,ready:true,clip:{hash:"test",audio_only:true,
            name:"stereo",volume:0.5,offset:0,length:8}},
        ]},
        }));
      }
      if (path === "/frame") {
        req.resume();
        req.on("end", () => {
          frames++;
          res.writeHead(204).end();
        });
        return;
      }
      if (path !== "/file/test") return res.writeHead(404).end();
      const offset = Number(req.headers.range?.match(/bytes=(\d+)/)?.[1] || 0);
      res.writeHead(206,{"Accept-Ranges":"bytes",
        "Content-Range":"bytes "+offset+"-"+(wav.length-1)+"/"+wav.length,
        "Content-Length":wav.length-offset,"Content-Type":"audio/wav"});
      res.end(wav.subarray(offset));
    });
    await new Promise(resolve=>server.listen(0,"127.0.0.1",resolve));
    const exe = process.env.CHROME || (process.platform === "win32"
      ? path.join(process.env.ProgramFiles,"Google/Chrome/Application/chrome.exe")
      : "google-chrome");
    browser = spawn(exe, ["--headless=new","--remote-debugging-port=0","--mute-audio","--no-first-run",
      "--autoplay-policy=no-user-gesture-required","--user-data-dir="+profile,
      "http://127.0.0.1:"+server.address().port+"/"],{windowsHide:true,stdio:"ignore"});
    for (let i=0;i<80 && !stall;i++) await sleep(100);
    await sleep(400);
    assert.ok(frames > 0, "Expected full-resolution frame uploads");
    const during = arrivals.filter(t=>t>=stall && t<stall+240).length;
    console.log("Frames",frames,"Packets",packets.length,"Report",report);
    assert.ok(during >= 7, "Audio stalled with the main thread: " + during);
    assert.equal(report.audioDrops, 0);
    assert.equal(report.rate, 1, "Audible clips should stay at normal speed");
    console.log("Audio packets during 240 ms main-thread stall", during);
    assert.ok(packets.length > 15, "Expected ongoing PCM delivery");
    assert.ok(packets.every(p=>p.length===rate/50*4));
    assert.ok(packets.some(p=>Math.abs(p.readInt16LE(0)-4000)<3 &&
      Math.abs(p.readInt16LE(2)+2000)<3),"Stereo samples should include clip and output gain");
    playing = false;
    await sleep(600);
    assert.ok(packets.at(-1).every(v=>v===0),"Pause should silence the microphone");
    console.log(rate, "Hz stereo mix, volume and pause passed");
  } finally {
    // Edge can relaunch under another PID. Close the disposable browser itself.
    const portFile=path.join(profile,"DevToolsActivePort");
    if(fs.existsSync(portFile)){
      const [port,endpoint]=fs.readFileSync(portFile,"utf8").trim().split(/\r?\n/);
      const control=new (require("ws"))("ws://127.0.0.1:"+port+endpoint);
      control.on("error",()=>control.terminate());
      control.once("open",()=>control.send(JSON.stringify({id:1,method:"Browser.close"})));
      await Promise.race([new Promise(r=>control.once("close",r)),sleep(4000,undefined,{ref:false})]);
      control.terminate();
    }
    if(browser && browser.exitCode===null)browser.kill();
    server.close();
    await fs.promises.rm(profile,{recursive:true,force:true,maxRetries:20,retryDelay:50});
  }
})().catch(e=>{console.error(e);process.exitCode=1;});
