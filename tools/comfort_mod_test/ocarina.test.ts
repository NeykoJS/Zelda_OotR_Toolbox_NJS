// node --experimental-strip-types --test tools/comfort_mod_test/ocarina.test.ts
// The mod itself (main.ts) over a made-up game that knows the thirteen songs: the notes it reads, and whether a Plus
// puts the ocarina away.
import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";

type Pad = { connected: boolean; buttons: Record<string, boolean>; left: { x: number; y: number } };
const game = {
  mode: "play", updates: [] as ((f: { frame: number; dt: number }) => void)[], filters: new Set<(d: Pad) => void>(),
  presses: [] as string[], pad: {} as Pad,
};
(globalThis as { game?: typeof game }).game = game;
const modules: Record<string, string> = {
  "longshot/game": "export const state = () => ({ mode: game.mode }); export const update = { on: (f) => game.updates.push(f) };",
  "longshot/input": "export const pad = { state: () => game.pad, intercept: (f) => { game.filters.add(f); return { off: () => game.filters.delete(f) }; } }; export const press = (b) => game.presses.push(b);",
  "longshot/log": "export default { info: () => {}, debug: () => {} };",
  "./options.ts": "export const TURBO_A = true; export const SKIP_WITH_X = true;",
};
registerHooks({ resolve: (name, context, next) => (modules[name] ? { url: "data:text/javascript," + encodeURIComponent(modules[name]), shortCircuit: true } : next(name, context)) });
await import("../../assets/comfort_mod/src/main.ts");

// The notes: up X, right A, left Y, and L and R.
const [U, R, L, D, N] = ["x", "a", "y", "l", "r"];
const SONGS: Record<string, string[]> = {
  zelda: [L, U, R, L, U, R], epona: [U, L, R, U, L, R], saria: [D, R, L, D, R, L], sun: [R, D, U, R, D, U],
  time: [R, N, D, R, N, D], storms: [N, D, U, N, D, U], minuet: [N, U, L, R, L, R], bolero: [D, N, D, N, R, D, R, D],
  serenade: [N, D, R, R, L], requiem: [N, D, N, R, D, N], nocturne: [L, R, R, N, L, R, D], prelude: [U, R, U, R, L, U],
  scarecrowX: [U, U, U, U, U, U, U, U], scarecrowA: [R, R, U, U, R, R, U, U], scarecrowMix: [U, N, D, L, R, U, D, U],
};

let frame = 0;
const FPS = 60;
/** One frame: `held` on the player's device; `ours` false when the game's last read was another controller's. */
function step(held: string | null, ours: boolean): Record<string, boolean> {
  const buttons = (on: boolean) => Object.fromEntries(["a", "b", "x", "y", "l", "r", "plus", "dpadLeft"].map((b) => [b, on && b === held]));
  game.pad = { connected: ours, buttons: buttons(ours), left: { x: 0, y: 0 } };
  for (const f of game.updates) f({ frame: frame++, dt: 1 / FPS });
  const read = structuredClone({ connected: true, buttons: buttons(true), left: { x: 0, y: 0 } });
  for (const f of game.filters) f(read);
  return read.buttons;
}
const hold = (held: string | null, seconds: number, ours: (i: number) => boolean) => { for (let i = 0; i < seconds * FPS; i++) step(held, ours(i)); };

type Rhythm = { every: number; length: number; ours: (i: number) => boolean };
/** Plays; returns the notes the game heard and the Pluses pressed. */
function song(notes: string[], wait: number, o: Rhythm) {
  const heard: string[] = [];
  let was: Record<string, boolean> = {};
  game.presses.length = 0;
  for (let i = 0; i < (wait + notes.length * o.every + 1) * FPS; i++) {
    const since = i / FPS - wait, k = Math.floor(since / o.every);
    const read = step(since >= 0 && k < notes.length && since - k * o.every < o.length ? notes[k] : null, o.ours(i));
    for (const b of [U, R, L, D, N, "b"]) if (read[b] && !was[b]) heard.push(b);   // (a B would put the ocarina away)
    was = read;
  }
  return { heard, pluses: game.presses.length };
}
/** Takes the ocarina out with the D-pad's left; the event is seen `gap` after. */
function inHand(notes: string[], gap: number, wait: number, o: Rhythm) {
  game.mode = "play";
  hold(null, 4, o.ours);
  hold("dpadLeft", 0.1, o.ours);
  hold(null, gap, o.ours);
  game.mode = "movie";
  return song(notes, wait, o);
}
/** A song lesson, the Skull Kids, the scarecrow: in the middle of an event, after a dialogue passed with A. */
function lesson(notes: string[], wait: number, o: Rhythm) {
  game.mode = "play";
  hold(null, 4, o.ours);
  game.mode = "movie";
  hold(null, 1, o.ours);
  hold("a", 0.1, o.ours);
  return song(notes, wait, o);
}

const DEVICES: Record<string, (i: number) => boolean> = { keyboard: () => true, "controller, one read in two empty": (i) => i % 2 === 0, "controller, two in three empty": (i) => i % 3 === 0 };
const SHORT = [[0.15, 0.08], [0.25, 0.1], [0.3, 0.2], [0.5, 0.15], [0.9, 0.4], [1.5, 0.2], [4.6, 0.3]];
const LONG = [[0.9, 0.7], [2, 1.6], [4, 3.5]];
for (const [device, ours] of Object.entries(DEVICES))
  for (const [name, notes] of Object.entries(SONGS)) {
    test(`${name}, ocarina in hand, ${device}`, () => {
      for (const gap of [0, 0.3, 1.5])
        for (const wait of [0, 0.5, 2, 12])
          for (const [every, length] of [...SHORT, ...LONG])
            assert.deepEqual(inHand(notes, gap, wait, { every, length, ours }), { heard: notes, pluses: 0 }, JSON.stringify({ gap, wait, every, length }));
    });
    test(`${name}, in a lesson, ${device}`, () => {
      for (const wait of [0.3, 2, 12])
        for (const [every, length] of SHORT)
          assert.deepEqual(lesson(notes, wait, { every, length, ours }), { heard: notes, pluses: 0 }, JSON.stringify({ wait, every, length }));
      // X notes of a whole second: still no Plus
      assert.equal(lesson(notes, 12, { every: 1.3, length: 1, ours }).pluses, 0);
    });
  }

test("a scene is still skipped after the ocarina", () => {
  for (const ours of Object.values(DEVICES)) {
    inHand(SONGS.prelude, 0, 0.5, { every: 0.3, length: 0.1, ours });
    game.mode = "play";
    hold(null, 4, ours);
    game.presses.length = 0;
    game.mode = "movie";
    hold(null, 1, ours);
    hold("x", 1.5, ours);
    assert.deepEqual(game.presses, ["plus"]);
  }
});

test("A held through a dialogue: the game sees one A, and B taps it can cancel a question with", () => {
  for (const ours of Object.values(DEVICES)) {
    game.mode = "play";
    hold(null, 4, ours);
    game.mode = "movie";
    let a = 0, b = 0, was: Record<string, boolean> = {};
    for (let i = 0; i < 5 * FPS; i++) {
      const read = step("a", ours(i));
      if (read.a && !was.a) a++;
      if (read.b && !was.b) b++;
      was = read;
    }
    game.mode = "play";
    for (let i = 0; i < FPS; i++) { const read = step("a", ours(i)); if (i > 0) assert.equal(read.b, false); assert.equal(read.a, false); }   // (no new talk)
    hold(null, 0.5, ours);
    let again = false;
    for (let i = 0; i < 12; i++) again = step("a", ours(i)).a;
    assert.ok(again, "a new press of A is the player's");
    hold(null, 0.5, ours);
    assert.equal(a, 1);
    assert.ok(b >= 40 && b <= 46, String(b));
  }
});

test("A held in free play stays held", () => {
  game.mode = "play";
  for (let i = 0; i < 3 * FPS; i++) assert.ok(step("a", true).a);
  hold(null, 0.5, () => true);
});
