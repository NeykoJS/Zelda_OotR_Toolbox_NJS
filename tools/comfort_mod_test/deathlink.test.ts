// node --experimental-strip-types --test tools/comfort_mod_test/deathlink.test.ts
// The DeathLink mod (main.ts) over a made-up game: when it makes Link fall, and when it must not.
import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";

const game = { updates: [] as ((f: { dt: number }) => void)[], value: 250, life: 12 as number | null, play: true, kills: 0 };
(globalThis as { game?: typeof game }).game = game;
const modules: Record<string, string> = {
  "longshot/game": "export const update = { on: (f) => game.updates.push(f) }; export const flags = { has: () => true, get: () => game.value };",
  "longshot/player": "export default { state: () => (game.life === null ? null : { life: game.life }), kill: () => { if (!game.play || !game.life) return false; game.kills++; return true; } };",
  "longshot/log": "export default { info: () => {} };",
};
registerHooks({ resolve: (name, context, next) => (modules[name] ? { url: "data:text/javascript," + encodeURIComponent(modules[name]), shortCircuit: true } : next(name, context)) });
await import("../../assets/deathlink_mod/src/main.ts");

const REQUEST = 0x40000000;
let beat = 0;
const run = (seconds: number, id: number | null, alive = true) => {
  for (let k = 0; k < seconds * 60; k++) {
    if (id !== null && alive && k % 15 === 0) game.value = REQUEST | (id << 8) | (beat = (beat + 1) & 255);
    for (const f of game.updates) f({ dt: 1 / 60 });
  }
};
const reset = () => { Object.assign(game, { value: 250, life: 12, play: true }); run(1, null); game.kills = 0; };

test("nothing asked, nothing done", () => { reset(); run(5, null); assert.equal(game.kills, 0); });
test("asked: Link falls; raised by a fairy, he is left alone", () => {
  reset(); run(1, 3); assert.ok(game.kills > 0);
  game.life = 0; run(1, 3); game.kills = 0;
  game.life = 40; run(5, 3); assert.equal(game.kills, 0);
  game.value = 250; run(1, null); run(1, 4); assert.ok(game.kills > 0);
});
test("out of play it waits, then does it", () => {
  reset(); game.play = false; run(20, 5); assert.equal(game.kills, 0);
  game.play = true; run(1, 5); assert.ok(game.kills > 0);
});
test("a request nobody keeps alive is not one", () => {
  reset(); game.play = false; run(1, 6); run(5, 6, false); game.play = true; run(5, 6, false);
  assert.equal(game.kills, 0);
});
test("no Link, no fall", () => { reset(); game.life = null; run(2, 7); assert.equal(game.kills, 0); });
