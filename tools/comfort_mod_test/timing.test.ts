// node --experimental-strip-types --test tools/comfort_mod_test/timing.test.ts
import assert from "node:assert/strict";
import test from "node:test";
import { type Held, PlayerPad, SkipWithX, TurboA } from "../../assets/comfort_mod/src/timing.ts";

type At = (t: number) => boolean;
const no: At = () => false, yes: At = () => true;
const between = (a: number, b: number): At => (t) => t >= a && t < b;

/** The number of times the turbo puts B down in `seconds` of A held. */
function taps(seconds: number, held: At, event: At, stick: (t: number) => number = () => 0, fps = 60) {
  const turbo = new TurboA();
  let downs = 0, was = false;
  for (let i = 0; i < seconds * fps; i++) {
    const t = i / fps, b = turbo.step(t, held(t), stick(t), event(t));
    if (b && !was) downs++;
    if (b) assert.ok(held(t) && event(t));
    was = b;
  }
  return downs;
}

function pluses(seconds: number, x: At, event: At, a: At = no, out: At = no) {
  const skip = new SkipWithX(), at: number[] = [];
  for (let i = 0; i < seconds * 60; i++) {
    const t = i / 60;
    if (skip.step(t, x(t), a(t), event(t), out(t))) at.push(t);
  }
  return at;
}

test("a short press in a dialogue: no B", () => assert.equal(taps(1, between(0, 0.4), yes), 0));
test("a held A taps B about ten times a second in a dialogue", () => {
  for (const fps of [30, 60, 120, 165]) { const downs = taps(2.3, yes, yes, undefined, fps); assert.ok(downs >= 17 && downs <= 20, `${fps}: ${downs}`); }
});
test("a held A in free play: no B, no sword", () => assert.equal(taps(3, yes, no), 0));
test("the stick moved: no B", () => assert.equal(taps(3, yes, yes, (t) => (t > 0.1 && t < 0.2 ? 1 : 0)), 0));
test("a small stick drift changes nothing", () => assert.ok(taps(2, yes, yes, () => 0.1) > 10));
test("the turbo stops with the event and starts again with the next", () => {
  const twice = taps(4, yes, (t) => t < 1 || (t >= 2 && t < 3));
  assert.ok(twice >= 14 && twice <= 16, String(twice));
});

/** The same, with the reads the game makes of other controllers coming back empty. */
function tapsThroughEmptyReads(empty: (i: number) => boolean, let_go = Infinity) {
  const player = new PlayerPad(), turbo = new TurboA();
  let downs = 0, was = false, lastDown = 0;
  for (let i = 0; i < 180; i++) {
    const t = i / 60, no = empty(i), a = !no && t < let_go;
    const held: Held = player.read(t, !no, { a, x: false, note: false, ocarina: false, stick: 0 });
    const down = turbo.step(t, held.a, held.stick, true);
    if (down && !was) downs++;
    if (down) lastDown = t;
    was = down;
  }
  return { downs, lastDown };
}
test("empty reads between the player's do not stop the turbo", () => {
  for (const empty of [(i: number) => i % 2 === 1, (i: number) => i % 3 !== 0, (i: number) => i % 7 === 0]) {
    const { downs } = tapsThroughEmptyReads(empty);
    assert.ok(downs >= 23 && downs <= 27, String(downs));
  }
});
test("A let go is let go, empty reads or not", () => assert.ok(tapsThroughEmptyReads((i) => i % 2 === 1, 1).lastDown < 1.05));
test("the controller gone for good: A is let go", () => assert.ok(tapsThroughEmptyReads((i) => i > 60).lastDown < 1.3));

test("X held in an event: one Plus, 1.2 s later", () => {
  const at = pluses(6, between(0.5, 5), yes);
  assert.equal(at.length, 1);
  assert.ok(Math.abs(at[0] - 1.7) < 0.02);
});
test("X let go before: no Plus", () => assert.deepEqual(pluses(3, between(0.5, 1.6), yes), []));
test("X in free play: no Plus", () => assert.deepEqual(pluses(4, between(0.5, 3), no), []));
test("the event ends before Plus: no pause menu", () => assert.deepEqual(pluses(4, between(0.5, 3), between(0, 1)), []));
test("X held since before the event: no Plus", () => assert.deepEqual(pluses(4, between(0.5, 3.5), between(0.55, 4)), []));
test("the ocarina out: no Plus", () => assert.deepEqual(pluses(4, between(0.5, 3.5), yes, no, yes), []));
test("just after A, X has to be held a little longer", () => {
  const at = pluses(6, between(0.5, 5), yes, between(0.2, 0.4));
  assert.equal(at.length, 1);
  assert.ok(Math.abs(at[0] - 2.9) < 0.03, String(at[0]));
});
