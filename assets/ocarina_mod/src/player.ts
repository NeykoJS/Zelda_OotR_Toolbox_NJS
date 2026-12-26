// When the ocarina is out, what the panel shows and which note is down. No game call here.
import type { Note, Song } from "./songs.ts";

/** The ocarina's button (the D-pad's left) this soon before an event: the event is the ocarina. */
const OCARINA_BUTTON = 3;
/** The event may be seen first. */
const OCARINA_LATE = 0.5;
/** Two events closer than this are one. */
const EVENT_END = 1;
/** The song sheet closes before the first note. */
const SHEET_CLOSES = 0.6;
const NOTE_DOWN = 0.12;
const NOTE_EVERY = 0.28;
/** The game names the song this long after the last note, or did not know it. */
const ANSWER = 4;
const FAILED_SHOWN = 4;

const near = 1e-6;   // (sums of frame times)

export interface Buttons {
  a: boolean; b: boolean; x: boolean; y: boolean; l: boolean; r: boolean; zl: boolean;
  dpadLeft: boolean; dpadRight: boolean; dpadDown: boolean;
}

/** Whether the ocarina is out, told from the player's buttons: the game does not say it to a mod without a rebuild. */
export class OcarinaOut {
  private button = -Infinity;
  private lastEvent = -Infinity;
  private since = -Infinity;
  out = false;

  step(now: number, b: Buttons, event: boolean): void {
    if (b.dpadLeft && !this.out) this.button = now;
    if (!event) {
      if (now - this.lastEvent >= EVENT_END) this.out = false;
      return;
    }
    if (now - this.lastEvent >= EVENT_END) this.since = now;
    this.lastEvent = now;
    // Y, L and R are notes, never dialogue buttons: someone asked for a song.
    if (b.y || b.l || b.r) this.out = true;
    if (now - this.since < OCARINA_LATE && now - this.button < OCARINA_BUTTON) this.out = true;
  }
}

export type View =
  | { kind: "hidden" }
  | { kind: "none" }
  | { kind: "choose"; name: string; at: number; count: number }
  | { kind: "playing"; name: string }
  | { kind: "failed" };

export class AutoPlayer {
  private songs: readonly Song[] = [];
  private at = 0;
  private open = false;
  private was = { left: false, right: false, down: false };
  private playing: { song: Song; from: number } | null = null;
  private failedAt = -Infinity;
  /** ZL and the D-pad stay hidden from the game until let go: the sheet must not open again, nor the ocarina go away. */
  private holdBack = false;
  /** The song to log, once. */
  started: Song | null = null;
  failed: Song | null = null;

  /** `learned` is asked only as the sheet opens. */
  step(now: number, b: Buttons, out: boolean, learned: () => readonly Song[]): void {
    this.started = this.failed = null;
    const pressed = { left: b.dpadLeft && !this.was.left, right: b.dpadRight && !this.was.right, down: b.dpadDown && !this.was.down };
    this.was = { left: b.dpadLeft, right: b.dpadRight, down: b.dpadDown };
    const p = this.playing;
    if (p) {
      // B is the player's way out; the event over, the notes would be Link's sword and items.
      if (!out || b.b) this.playing = null;
      else if (now - p.from > SHEET_CLOSES + p.song.notes.length * NOTE_EVERY + ANSWER) {
        this.playing = null;
        this.failedAt = now;
        this.failed = p.song;
      }
    }
    if (this.holdBack && !this.playing && !b.zl && !b.dpadLeft && !b.dpadRight && !b.dpadDown) this.holdBack = false;
    const open = out && b.zl && !this.playing && !this.holdBack;
    if (open && !this.open) {
      const before = this.songs[this.at]?.id;
      this.songs = learned();
      this.at = Math.max(0, this.songs.findIndex((s) => s.id === before));
      this.failedAt = -Infinity;
    }
    this.open = open;
    const n = this.songs.length;
    if (!open || !n) return;
    if (pressed.right) this.at = (this.at + 1) % n;
    else if (pressed.left) this.at = (this.at + n - 1) % n;
    else if (pressed.down) {
      this.playing = { song: this.songs[this.at], from: now };
      this.started = this.songs[this.at];
      this.holdBack = true;
      this.open = false;
    }
  }

  /** The game knew a song: over. */
  recognised(): void { this.playing = null; }

  /** The note to hold now. */
  note(now: number): Note | null {
    const p = this.playing;
    if (!p) return null;
    const since = now - p.from - SHEET_CLOSES + near;
    if (since < 0) return null;
    const i = Math.floor(since / NOTE_EVERY);
    return i < p.song.notes.length && since - i * NOTE_EVERY < NOTE_DOWN ? p.song.notes[i] : null;
  }

  /** The player's own notes and ZL are kept from the game while the mod plays. */
  get plays(): boolean { return this.playing !== null; }
  get hidesSheet(): boolean { return this.holdBack; }
  get hidesDpad(): boolean { return this.open || this.holdBack; }

  view(now: number): View {
    if (this.playing) return { kind: "playing", name: this.playing.song.name };
    if (this.open) return this.songs.length ? { kind: "choose", name: this.songs[this.at].name, at: this.at + 1, count: this.songs.length } : { kind: "none" };
    return now - this.failedAt < FAILED_SHOWN ? { kind: "failed" } : { kind: "hidden" };
  }
}
