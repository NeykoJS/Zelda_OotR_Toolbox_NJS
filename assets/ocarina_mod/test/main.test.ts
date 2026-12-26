// Longshot.exe mod test assets/ocarina_mod: the mod on Longshot's own fake game (docs/modding/testing.md of Longshot 4.2).
import type { FakeGame, Tests } from "longshot/testing";
import { SONGS } from "../src/songs.ts";

const dt = { dt: 1 / 60 };
const NONE = { a: false, b: false, x: false, y: false, l: false, r: false, zl: false, dpadLeft: false, dpadRight: false, dpadDown: false };
/** What the player holds, and nothing else. */
const hold = (game: FakeGame, buttons: Partial<typeof NONE>) => { game.input.setPad({ buttons: { ...NONE, ...buttons } }); };
const NOTES = ["l", "r", "a", "y", "x"] as const;

async function start(game: FakeGame, learned: readonly string[]) {
  for (const s of SONGS) game.setFlag(s.flag, learned.includes(s.id) ? 1 : 0, { kind: "bool" });
  game.enterMap("HyruleField_Child");
  await game.frames(5, dt);
}
async function takeOut(game: FakeGame) {
  hold(game, { dpadLeft: true });
  await game.frames(6, dt);
  hold(game, {});
  await game.frames(20, dt);
  game.setState({ mode: "movie" });
  await game.frames(30, dt);
}
async function tap(game: FakeGame, button: "dpadLeft" | "dpadRight" | "dpadDown") {
  hold(game, { zl: true, [button]: true });
  await game.frames(5, dt);
  const read = game.input.gameReads.buttons[button];
  hold(game, { zl: true });
  await game.frames(5, dt);
  return read;
}
/** The notes the game hears, and whether it saw ZL. */
async function listen(game: FakeGame, seconds: number) {
  const heard: string[] = [];
  let zl = false;
  let was: Record<string, boolean> = {};
  for (let i = 0; i < seconds * 60; i++) {
    await game.frames(1, dt);
    const b = game.input.gameReads.buttons;
    zl ||= b.zl;
    for (const n of NOTES) if (b[n] && !was[n]) heard.push(n);
    was = { ...b };
  }
  return { heard: heard.join(""), zl };
}
const shows = (game: FakeGame, text: string | RegExp) => game.ui.query(text) !== null;

export default {
  "every song is played note for note, ZL still held": { fake: true, run: async (game, assert) => {
    await start(game, SONGS.map((s) => s.id));
    await takeOut(game);
    for (const song of SONGS) {
      hold(game, { zl: true });
      await game.frames(5, dt);
      assert.ok(shows(game, song.name), song.name);
      assert.equal(await tap(game, "dpadDown"), false, "the D-pad is kept from the game");
      const { heard, zl } = await listen(game, 3.5);
      assert.equal(heard, song.notes.join(""), song.name);
      assert.equal(zl, false, "the sheet stays shut");
      game.playSong(song.id as "sunsSong");
      await game.frames(2, dt);
      hold(game, {});
      await game.frames(5, dt);
      hold(game, { zl: true });
      await game.frames(2, dt);
      await tap(game, "dpadRight");
      hold(game, {});
      await game.frames(2, dt);
    }
  } },

  "only learned songs are offered": { fake: true, run: async (game, assert) => {
    await start(game, ["sunsSong", "songOfTime"]);
    await takeOut(game);
    hold(game, { zl: true });
    await game.frames(5, dt);
    assert.ok(shows(game, "Chant du soleil"));
    // Its lowest line (22 px of text, 14 of padding below) ends above the wheel of songs: 155 of 1080 lines.
    const last = game.ui.layout(game.ui.query("jouer")!)!;
    assert.ok(last.y + last.height + 14 < 150, JSON.stringify(last));
    assert.equal(await tap(game, "dpadRight"), false);
    assert.ok(shows(game, "Chant du temps"));
    await tap(game, "dpadRight");
    assert.ok(shows(game, "Chant du soleil"));
  } },

  "no song learned: it says so and plays nothing": { fake: true, run: async (game, assert) => {
    await start(game, []);
    await takeOut(game);
    hold(game, { zl: true });
    await game.frames(5, dt);
    assert.ok(shows(game, /Aucun chant/));
    await tap(game, "dpadDown");
    assert.equal((await listen(game, 3)).heard, "");
  } },

  "in play, in a plain dialogue or a scene, nothing shows and the pad is untouched": { fake: true, run: async (game, assert) => {
    await start(game, SONGS.map((s) => s.id));
    for (const mode of ["play", "movie"] as const) {
      game.setState({ mode });
      await game.frames(300, dt);
      hold(game, { zl: true, dpadDown: true });
      await game.frames(5, dt);
      assert.equal(game.input.gameReads.buttons.dpadDown, true, mode);
      assert.equal(game.input.gameReads.buttons.zl, true, mode);
      assert.ok(!shows(game, /Berceuse/), mode);
      hold(game, {});
      await game.frames(5, dt);
    }
  } },

  "B stops it, and so does the end of the event": { fake: true, run: async (game, assert) => {
    await start(game, ["songOfStorms"]);
    await takeOut(game);
    hold(game, { zl: true });
    await game.frames(5, dt);
    await tap(game, "dpadDown");
    await listen(game, 0.8);
    hold(game, { b: true });
    await game.frames(5, dt);
    assert.equal(game.input.gameReads.buttons.b, true, "B is the player's");
    hold(game, {});
    assert.equal((await listen(game, 3)).heard, "");
    hold(game, { zl: true });
    await game.frames(5, dt);
    await tap(game, "dpadDown");
    game.setState({ mode: "play" });
    await game.frames(65, dt);
    assert.equal((await listen(game, 3)).heard, "", "no note reaches Link in play");
  } },

  "a song the game does not know is said": { fake: true, run: async (game, assert) => {
    await start(game, ["songOfStorms"]);
    await takeOut(game);
    hold(game, { zl: true });
    await game.frames(5, dt);
    await tap(game, "dpadDown");
    hold(game, {});
    await listen(game, 7);
    assert.ok(shows(game, /pas reconnu/));
    await listen(game, 5);
    assert.ok(!shows(game, /pas reconnu/));
  } },

  "the song sheet pausing the game changes nothing": { fake: true, run: async (game, assert) => {
    await start(game, ["songOfStorms"]);
    await takeOut(game);
    game.setState({ mode: "paused" });
    hold(game, { zl: true });
    await game.frames(120, dt);
    await tap(game, "dpadDown");
    game.setState({ mode: "movie" });
    assert.equal((await listen(game, 3)).heard, "lrxlrx");
  } },
} satisfies Tests;
