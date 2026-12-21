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
    env: { ...env, PILOTAV_NO_BROWSER: "1", PILOTAV_TEST_LOOPBACK:"1", PILOTAV_OBS_ADDR:"127.0.0.1:0", ...opts },
    windowsHide: true,
    stdio: ["ignore", "pipe", "inherit"],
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
(async () => {
  const browser = await chromium.launch({
    channel: process.env.TEST_BROWSER || "chrome",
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
    await desk.click('[data-page="Media"]');
    await desk.setInputFiles("#mediaFile", path.resolve(process.argv[2]));
    await desk.waitForFunction(() =>
      document.querySelector("#uploadStatus").textContent.includes("Uploaded"),
    );
    await desk.click('[data-page="Playback"]');

    const local = await launch("playback", {
      PILOTAV_CACHE: root + "/cache",
      PILOTAV_PLAYBACK_PORT: "0",
      LOCALAPPDATA: path.resolve(root, "stage"),
      XDG_STATE_HOME: path.resolve(root, "stage"),
      PILOTAV_PLAYER_NAME: "Stage",
      PILOTAV_SHOW: new URL(base).host,
      PILOTAV_OUTPUT: "Program",
      PILOTAV_GRACE: "1",
    });
    const other = await launch("playback", {
      PILOTAV_CACHE: root + "/second",
      PILOTAV_PLAYBACK_PORT: "0",
      LOCALAPPDATA: path.resolve(root, "lobby"),
      XDG_STATE_HOME: path.resolve(root, "lobby"),
      PILOTAV_PLAYER_NAME: "Lobby",
      PILOTAV_SHOW: new URL(base).host,
      PILOTAV_GRACE: "1",
    });
    const lobby = await browser.newPage();
    await lobby.goto(other);
    await desk.click('[data-page="Playback"]');
    const row = desk.locator("#mediaDevices tr").filter({ hasText: "Lobby" });
    assert.equal(await lobby.locator("button").count(), 0);
    await row.locator("[data-claim]").click();
    await desk
      .locator("#mediaDevices tr")
      .filter({ hasText: "Stage" })
      .locator("[data-claim]")
      .click();
    async function setup(row, feed, extra = false) {
      await row.locator("[data-setup]").click();
      await desk.fill("#sharedFeed", feed);
      await desk.fill("#outputGrace", "1");
      await desk.fill("[name=volume]", "0");
      if (extra) {
        await desk.click("#addOutput");
        const card = desk.locator(".destinationCard").last();
        if (process.platform === "win32") {
          await card.locator("[name=audio]").selectOption("mic");
          await card.locator("[name=mode]").selectOption("camera");
          assert.match(await card.locator("small").innerText(), /PilotAV Output 2 Mic/);
          await card.locator("[name=mode]").selectOption("window");
          assert.equal(await card.locator("[name=audio]").inputValue(), "mic");
          await card.locator("[name=audio]").selectOption("off");
        }
        await card.locator("[name=source]").fill("Lobby screen");
        await card.locator("[name=resolution]").selectOption("1920×1080");
      }
      await desk.click("#saveOutputs");
      await desk.waitForSelector("#playbackSetup", { state: "hidden" });
    }
    await setup(row, "Lobby screen");
    await lobby.waitForFunction(() => data?.clock?.output === "Lobby screen");
    assert.equal(await lobby.evaluate(() => data.active), false);
    await setup(row, "Program");
    const stage = desk.locator("#mediaDevices tr").filter({ hasText: "Stage" });
    await setup(stage, "Program", true);
    await lobby.waitForFunction(() => data?.clock?.output === "Program");
    await desk.click('[data-page="Timeline"]');
    await desk.click("#mediaOpen");
    const devices = await api("playback/link");
    await desk.selectOption(
      ".batchTarget select",
      devices.find((d) => d.name === "Stage").id,
    );
    await desk.click("#batchAdd");
    await desk.waitForSelector("[data-engine]");
    assert.equal(await desk.locator("[data-media]").count(), 0);
    await desk.click("[data-add-media]");
    await desk.waitForSelector("#mediaList option", { state: "attached" });
    assert.equal(await desk.isVisible("#mediaOutput"), false);
    await desk.fill("#mediaStart", "9.45");
    await desk.click("#mediaSave");
    await desk.waitForSelector("[data-media]");
    const wave = desk.locator('[data-engine="0"] .waveReady canvas').first();
    await wave.waitFor({state:"visible", timeout:60000});
    assert.ok(await wave.evaluate(c => c.width <= 8192 && c.height > 0));
    await desk.click("[data-add-media]");
    await desk.waitForSelector("#mediaList option", { state: "attached" });
    await desk.fill("#mediaLength", "5");
    await desk.click("#mediaSave");
    await desk.waitForSelector('[data-engine="0"] [data-media="1"]');
    const programmed = (await api("state")).show.timelines[0].playback;
    assert.deepEqual(
      programmed[0].clips.map((c) => c.start),
      [0, 9.45],
    );
    await edit("transport", { mode: "seek", position: 23.45 });
    await lobby.waitForFunction(() => data?.clock?.position === 23.45);
    assert.equal(await lobby.evaluate(() => data.clock.clips.length), 0);
    await desk.waitForFunction(() => current()?.position === 23.45);
    await desk.click("#addTrack");
    await desk.selectOption('[aria-label="Track type"]', "playback");
    await desk.click("#batchAdd");
    await desk.waitForSelector('[data-engine="1"]');
    await desk.click('[data-engine="1"] [data-add-media]');
    await desk.waitForSelector("#mediaList option", { state: "attached" });
    assert.equal(await desk.inputValue("#mediaStart"), "23.45");
    await desk.fill("#mediaStart", "9.45");
    await desk.click("#mediaSave");
    await desk.waitForSelector('[data-engine="1"] [data-media]');
    await lobby.waitForFunction(() => data?.clock?.clips?.[0]?.ready);
    await desk.click('[data-page="Playback"]');
    async function start(row) {
      await row.locator("[data-run]").click();
      await desk.click('#question [value="ok"]');
    }
    await start(row);
    await lobby.waitForFunction(() => Math.abs(report.frame - 14) < 0.04);
    const page = await browser.newPage();
    page.on("pageerror", console.error);
    page.setDefaultTimeout(10000);
    await page.goto(local);
    await start(stage);
    const aux = await browser.newPage();
    await aux.goto(local + "?channel=1");
    await aux.waitForFunction(
      () => running && canvas.width === 1920 && data.clock.clips.length === 0,
    );
    assert.equal(await aux.evaluate(() => data.channel.audio), "off");
    const read = async () =>
      (await api("playback/link")).find((d) => d.name === "Stage")?.report
        ?.renderer;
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
    const both = await api("playback/link");
    assert.equal(both.length, 2);
    assert.ok(both.every((d) => d.online && d.report.renderer.running));
    assert.notEqual(both[0].report.id, both[1].report.id);
    const duplicate = await fetch(base + "/playback/clock", {
      method: "POST",
      headers: {
        Authorization: "unpaired",
        "Content-Type": "application/json",
      },
      body: JSON.stringify({ id: "different-computer" }),
    });
    assert.equal(duplicate.status, 401);
    await row.locator("[data-run]").click();
    await lobby.waitForFunction(() => !running && layers.size === 0);
    await row.locator("[data-remove]").click();
    await desk.click('#question [value="ok"]');
    await lobby.waitForFunction(() => data?.clock?.revoked);
    assert.equal((await api("playback/link")).length, 1);
    console.log(
      "Two receivers claimed, mirrored Program and released independently",
    );
    await edit("transport", { mode: "play" });
    await wait((r) => r.frame > 14.6 && Math.abs(r.frame - r.target) < 0.15);
    await edit("transport", { mode: "pause" });
    await edit("transport", { mode: "seek", position: 12.95 });
    await wait((r) => Math.abs(r.frame - 3.5) < 0.04);
    assert.equal((await api("state")).armed, false);
    children[0].kill();
    await page.waitForFunction(() => report.error === "Lost Show connection");
    await page.waitForTimeout(1500);
    assert.equal(await page.evaluate(() => layers.size), 0);
    console.log("Playback passed");
  } finally {
    await browser.close();
    for (const child of children) child.kill();
    fs.rmSync(root,{recursive:true,force:true,maxRetries:40,retryDelay:50});
  }
})().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
