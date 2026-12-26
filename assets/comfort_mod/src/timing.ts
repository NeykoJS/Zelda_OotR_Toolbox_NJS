// When the turbo taps and when Plus follows X. No game call here: tools/comfort_mod_test runs this file alone.

/** A held this long before the first tap: a short press stays one press, and so does a note in a song lesson. */
const HOLD_DELAY = 0.5;
const PRESS = 0.05;
const RELEASE = 0.05;
/** The left stick moved past this: Link pulls or pushes, that hold of A stays a plain hold. */
const STICK_DEAD = 0.37;

/** X held this long passes the scene: a note is let go sooner. */
const SKIP_DELAY = 1.2;
const SKIP_HOLD = 0.12;
/** Two events closer than this are one. */
const EVENT_END = 1;
/** An event that starts this soon after the ocarina's button (the D-pad's left) is the ocarina. */
const OCARINA_BUTTON = 3;
/** The button seen this late in an event still counts: the event may be seen first. */
const OCARINA_LATE = 0.5;
/** A and X are dialogue buttons and notes: after one, the other waits this long. */
const NOTE_QUIET = 2.5;

const near = 1e-6;   // (sums of frame times)

/** What the player holds, as far as the turbo and the skip look. */
export interface Held {
  a: boolean; x: boolean;
  /** Y, L or R: notes, never dialogue buttons. */
  note: boolean;
  /** The D-pad's left takes the ocarina out. */
  ocarina: boolean;
  stick: number;
}
const NOTHING: Held = { a: false, x: false, note: false, ocarina: false, stick: 0 };
/** Reads without a controller believed after this long. */
const EMPTY_AFTER = 0.25;

/** The game asks for several controllers in turn and `pad.state()` is its last answer: one that is not the player's
 *  comes back empty (`connected` false, nothing held) while A is still down. Those reads are no let-go. */
export class PlayerPad {
  private last = NOTHING;
  private at = -Infinity;

  read(now: number, connected: boolean, held: Held): Held {
    if (connected) {
      this.last = held;
      this.at = now;
    } else if (now - this.at >= EMPTY_AFTER) {
      this.last = NOTHING;
    }
    return this.last;
  }
}

/** A held in an event: B is tapped, and the game sees A let go until the player lets it go. B passes a line as A does, but at a question it gives the
 *  answer the game keeps for cancelling, where A would take the one under the cursor (buy, « tell me again »…): a mod
 *  can't see a question without one more permission. */
export class TurboA {
  private start: number | null = null;
  private moved = false;
  /** A is hidden from the game: still down when the dialogue ends, it would start the next one. */
  hidesA = false;

  /** Whether B is to be down now; `stick` is how far the left stick is, 0 to 1. */
  step(now: number, held: boolean, stick: number, event: boolean, notes = false): boolean {
    if (!held) {
      this.start = null;
      this.hidesA = false;
      return false;
    }
    if (this.start === null) {
      this.start = now;
      this.moved = false;
    }
    if (stick > STICK_DEAD || notes) this.moved = true;   // (B would put the ocarina away)
    const since = now - this.start - HOLD_DELAY + near;
    // Only in an event: in free play B is the sword.
    if (since < 0 || this.moved || !event) return false;
    this.hidesA = true;
    return since % (PRESS + RELEASE) < PRESS;
  }

  /** Whether A or B may have to be changed: the filter costs up to a frame of delay, so it is only there then. */
  active(event: boolean): boolean {
    return this.hidesA || (this.start !== null && !this.moved && event);
  }
}

/** Whether X and A may be notes, told from the player's buttons alone: the game does not say that it waits for notes
 *  to a mod without one more permission. */
export class Notes {
  private lastButton = -Infinity;
  private lastEvent = -Infinity;
  private eventSince = -Infinity;
  private lastX = -Infinity;
  /** The ocarina is out, or a song is played: until the event ends, X never passes the scene and the turbo never taps. */
  out = false;

  step(now: number, held: Held, event: boolean): void {
    if (held.ocarina) this.lastButton = now;
    if (!event) {
      if (now - this.lastEvent >= EVENT_END) this.out = false;
      return;
    }
    if (now - this.lastEvent >= EVENT_END) {
      this.eventSince = now;
      this.lastX = -Infinity;
    }
    this.lastEvent = now;
    if (held.x) this.lastX = now;
    if (held.note) this.out = true;
    if (now - this.eventSince < OCARINA_LATE && now - this.lastButton < OCARINA_BUTTON) this.out = true;
  }

  /** A may be a note: the ocarina is out, or X was just played in a song lesson. */
  a(now: number): boolean { return this.out || now - this.lastX < NOTE_QUIET; }
}

export class SkipWithX {
  private x = false;
  private since: number | null = null;
  private lastA = -Infinity;

  /** True on the frame Plus is to be pressed: once for each hold of X. */
  step(now: number, x: boolean, a: boolean, event: boolean, out: boolean): boolean {
    const down = x && !this.x;
    this.x = x;
    if (a) this.lastA = now;
    // The event over, Plus would open the pause menu; the ocarina out, Plus would put it away.
    if (!x || !event || out) this.since = null;
    else if (down) this.since = now;
    if (this.since === null || now - this.since + near < SKIP_DELAY || now - this.lastA < NOTE_QUIET) return false;
    this.since = null;
    return true;
  }
}

export const PLUS_SECONDS = SKIP_HOLD;
