// Turbo A and « Passer avec X », both only while the game plays an event (a dialogue, a cutscene, a chest):
// in free play A held is A held (diving, carrying) and Plus would open the pause menu.
import { state, update } from "longshot/game";
import { pad, press } from "longshot/input";
import log from "longshot/log";
import { SKIP_WITH_X, TURBO_A } from "./options.ts";
import { Notes, PLUS_SECONDS, PlayerPad, SkipWithX, TurboA } from "./timing.ts";

const player = new PlayerPad();
const turbo = new TurboA();
const skip = new SkipWithX();
const notes = new Notes();
let now = 0;
let bDown = false;
let filter: { off(): void } | null = null;
/** The hold of A in progress, for the log. */
let hold: { from: number; frames: number; empty: number; event: number; taps: number; filtered: number; stick: number } | null = null;

function follow(a: boolean, was: boolean, connected: boolean, event: boolean, stick: number): void {
  if (a) {
    hold ??= { from: now, frames: 0, empty: 0, event: 0, taps: 0, filtered: 0, stick: 0 };
    hold.frames++;
    if (!connected) hold.empty++;
    if (event) hold.event++;
    if (bDown && !was) hold.taps++;
    hold.stick = Math.max(hold.stick, stick);
  } else if (hold) {
    if (hold.event && now - hold.from >= 0.5) {
      log.info(`A held ${(now - hold.from).toFixed(1)} s: ${hold.taps} presses of B, ${hold.frames} frames (${hold.event} in an event, ${hold.empty} empty reads, ${hold.filtered} filtered), stick ${hold.stick.toFixed(2)}`);
    }
    hold = null;
  }
}

update.on((f) => {
  now += f.dt;
  const p = pad.state();
  const event = state().mode === "movie";
  const b = p.buttons;
  const held = player.read(now, p.connected, { a: b.a, x: b.x, note: b.y || b.l || b.r, ocarina: b.dpadLeft, stick: Math.hypot(p.left.x, p.left.y) });
  const wasOut = notes.out;
  notes.step(now, held, event);
  if (notes.out !== wasOut) log.info(notes.out ? "Ocarina or notes: X and A left alone until the event ends" : "Ocarina or notes over");

  if (TURBO_A) {
    const was = bDown;
    bDown = turbo.step(now, held.a, held.stick, event, notes.a(now));
    follow(held.a, was, p.connected, event, held.stick);
    if (turbo.active(event)) {
      filter ??= pad.intercept((draft) => {
        if (turbo.hidesA) draft.buttons.a = false;
        if (bDown) draft.buttons.b = true;
        if (hold) hold.filtered++;
      });
    } else if (filter) {
      filter.off();
      filter = null;
    }
  }
  if (SKIP_WITH_X && skip.step(now, held.x, held.a, event, notes.out)) {
    press("plus", { seconds: PLUS_SECONDS });
    log.info("X held in an event: Plus pressed");
  }
});

log.info(`Turbo A ${TURBO_A ? "on" : "off"}, skip with X ${SKIP_WITH_X ? "on" : "off"}`);
