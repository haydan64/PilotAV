// Exercise the actual renderer with a known stereo signal and no sound hardware.
const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");
const fs = require("node:fs");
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
  const browser = await chromium.launch({
    channel:"chrome", headless:true,
    args:["--mute-audio","--autoplay-policy=no-user-gesture-required"],
  });
  try {
    const page = await browser.newPage();
    const packets = [];
    const start = Date.now();
    let playing = true;
    page.on("pageerror",console.error);
    await page.route("http://127.0.0.1/**", async route => {
      const path = new URL(route.request().url()).pathname;
      if (path === "/") return route.fulfill({
        contentType:"text/html",body:fs.readFileSync("playback/web/index.html"),
      });
      if (path === "/clock") return route.fulfill({json:{
        active:true, native_audio:true, age:0, grace:3, sink:"",
        channel:{mode:"none",width:854,height:480,fps:30,audio:"mic",volume:50},
        clock:{playing,position:(Date.now()-start)/1000,clips:[
          {from:0,until:8,start:0,ready:true,clip:{hash:"test",audio_only:true,
            name:"stereo",volume:0.5,offset:0,length:8}},
        ]},
      }});
      if (path === "/pcm") {
        packets.push(route.request().postDataBuffer());
        return route.fulfill({status:204});
      }
      const offset = Number(route.request().headers().range?.match(/bytes=(\d+)/)?.[1] || 0);
      return route.fulfill({status:206,headers:{"Accept-Ranges":"bytes",
        "Content-Range":"bytes "+offset+"-"+(wav.length-1)+"/"+wav.length},
        contentType:"audio/wav",body:wav.subarray(offset)});
    });
    await page.goto("http://127.0.0.1/");
    await page.waitForTimeout(1800);
    assert.ok(packets.length > 15, "Expected ongoing PCM delivery");
    assert.ok(packets.every(p=>p.length===3840));
    assert.ok(packets.some(p=>Math.abs(p.readInt16LE(0)-4000)<3 &&
      Math.abs(p.readInt16LE(2)+2000)<3),"Stereo samples should include clip and output gain");
    playing = false;
    await page.waitForTimeout(450);
    assert.ok(packets.at(-1).every(v=>v===0),"Pause should silence the microphone");
    console.log("48 kHz stereo mix, volume and pause passed");
  } finally { await browser.close(); }
})().catch(e=>{console.error(e);process.exitCode=1;});
