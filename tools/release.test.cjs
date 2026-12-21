const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const app = fs.readFileSync(require.resolve("../show/web/app.js"), "utf8");
const dispatch = app.slice(app.indexOf("async function send("), app.indexOf('$("login").onsubmit'));

test("busy console dispatches only immediate releases and preserves edit state", async () => {
  const calls = [];
  const context = vm.createContext({
    busy: true, online: true, state: { rev: 7 }, val: () => "",
    api: async (path, body) => calls.push([path, body.action]),
    sync: async () => {}, tell: () => {},
  });
  vm.runInContext(dispatch, context);
  for (const op of ["arm", "sandbox"]) {
    const enable = op === "sandbox";
    assert.equal(await context.send({op, enable}), true);
    assert.equal(await context.send({op, enable: !enable}), false);
    assert.equal(context.busy, true);
  }
  assert.equal(await context.send({op: "save"}), false);
  context.online = false;
  assert.equal(await context.send({op: "arm", enable: false}), false);
  assert.deepEqual(calls, [["action", {op:"arm",enable:false}], ["action", {op:"sandbox",enable:true}]]);
});
