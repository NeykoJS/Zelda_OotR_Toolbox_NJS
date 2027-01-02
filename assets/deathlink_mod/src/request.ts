// What the Toolbox asks, through one counter of the game's memory (src/archipelago/deathlink.rs writes it, nothing else).
// The counter's own small value: nothing asked. Above REQUEST: « Link must fall », the request's number, and a beat that
// changes while the Toolbox still asks. A request left in a save, or by a Toolbox that was closed, has no beat.
export const REQUEST = 0x40000000;
/** Seconds without a new beat after which nobody asks any more. */
export const SILENCE = 3;

export class Request {
  private last: number | null = null;
  private beat = -Infinity;
  private asked = -1;
  private served = -1;

  /** One frame: whether Link must fall now. `life`: in quarter hearts, null when it is not known. */
  step(now: number, value: number, life: number | null): boolean {
    if (value !== this.last) {
      if (this.last !== null) this.beat = now;
      this.last = value;
    }
    if (value < REQUEST) {
      this.asked = this.served = -1;
      return false;
    }
    const id = value >> 8;
    if (life === 0 && this.asked === id) this.served = id;   // (a fairy may raise him: once is enough)
    return life !== null && life > 0 && id !== this.served && now - this.beat <= SILENCE;
  }

  /** The game took the hit of this request: true the first time. */
  taken(value: number): boolean {
    const id = value >> 8;
    const first = this.asked !== id;
    this.asked = id;
    return first;
  }
}
