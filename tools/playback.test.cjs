// Run with a local media fixture, playwright-core and Chrome. No live outputs.
const { chromium } = require("playwright-core"),
  { spawn } = require("node:child_process"),
  fs = require("node:fs"),
  assert = require("node:assert/strict"),
  path = require("node:path");
const root = fs.mkdtempSync("target/playback-"),
  children = [];
async function launch(role, opts) {
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([k]) => !k.startsWith("PILOTAV_")),
  );
  const p = spawn("target/debug/pilotav-" + role, [], {
    env: { ...env, ...opts },
    windowsHide: true,
    stdio: ["ignore", "pipe", "inherit"],
  });
  children.push(p);
  for await (const line of p.stdout) {
    const match = line.toString().match(/http:\/\/127\.0\.0\.1:\d+[^\s]*/);
    if (match) return match[0];
  }
  throw Error("Failed startup");
}
(async () => {
  const browser = await chromium.launch({
    channel: "chrome",
    headless: true,
    args: ["--mute-audio"],
  });
  try {
    const base = await launch("show", {
      PILOTAV_BIND: "127.0.0.1:0",
      PILOTAV_DATA: root,
      PILOTAV_OPERATOR: "operator-test",
      PILOTAV_DEST: "127.0.0.1",
    });
    let token = "";
    async function api(route, data) {
      const r = await fetch(base + "/" + route, {
        method: data ? "POST" : "GET",
        headers: { Authorization: token, "Content-Type": "application/json" },
        body: JSON.stringify(data),
      });
      if (!r.ok) throw Error(await r.text());
      return r.json();
    }
    async function edit(op, extra = {}) {
      return api("action", {
        sheet: "Main",
        selection: [],
        rev: (await api("state")).rev,
        action: { op, index: 0, ...extra },
      });
    }
    token = (
      await api("login", { user: "operator", password: "operator-test" })
    ).token;
    await edit("timeline", { name: "Main" });
    const desk = await browser.newPage();
    desk.setDefaultTimeout(8000);
    desk.on("pageerror", console.error);
    await desk.goto(base + "/#Timeline");
    await desk.fill("#password", "operator-test");
    await desk.click("#login button");
    await desk.click("#mediaOpen");
    await desk.setInputFiles("#mediaFile", path.resolve(process.argv[2]));
    await desk.waitForFunction(() =>
      document.querySelector("#mediaMsg").textContent.includes("Uploaded"),
    );
    await desk.fill("#mediaStart", "9.45");
    await desk.click("#mediaLink");
    await desk.waitForSelector("#mediaKey:visible");
    const key = await desk.inputValue("#mediaKey");
    await desk.click("#mediaSave");
    await desk.waitForSelector("[data-media]");
    await edit("transport", { mode: "seek", position: 23.45 });
    const local = await launch("playback", {
      PILOTAV_CACHE: root + "/cache",
      PILOTAV_PLAYBACK_PORT: "0",
      PILOTAV_PLAYBACK_KEY: key,
      PILOTAV_SHOW: new URL(base).host,
      PILOTAV_OUTPUT: "Program",
      PILOTAV_GRACE: "1",
    });
    const page = await browser.newPage();
    page.on("pageerror", console.error);
    page.setDefaultTimeout(10000);
    await page.goto(local);
    await page.check("#mute");
    await page.click("#start");
    const read = async () => (await api("media")).devices[0]?.report?.renderer;
    const wait = async (test) => {
      for (let i = 0; i < 100; i++) {
        const report = await read();
        if (report && test(report)) {
          console.log(report);
          return;
        }
        await page.waitForTimeout(100);
      }
      throw Error(
        JSON.stringify([
          await read(),
          await page.locator("footer").innerText(),
        ]),
      );
    };
    await wait((r) => Math.abs(r.frame - 14) < 0.04);
    await edit("transport", { mode: "play" });
    await wait((r) => r.frame > 14.6 && Math.abs(r.frame - r.target) < 0.15);
    await edit("transport", { mode: "pause" });
    await edit("transport", { mode: "seek", position: 12.95 });
    await wait((r) => Math.abs(r.frame - 3.5) < 0.04);
    assert.equal((await api("state")).armed, false);
    children[0].kill();
    await page.waitForFunction(() =>
      document
        .querySelector("#position")
        .textContent.includes("Connection lost"),
    );
    await page.waitForTimeout(1500);
    assert.equal(await page.evaluate(() => layers.size), 0);
    console.log("Playback passed");
  } finally {
    await browser.close();
    for (const child of children) child.kill();
  }
})().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
