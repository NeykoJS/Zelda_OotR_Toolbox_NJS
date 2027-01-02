// DeathLink (Archipelago): the Toolbox hears that a player died, this makes Link fall through the game's own damage,
// so a fairy in a bottle saves him as from any defeat. Link's own death is read by the Toolbox, not here.
import { flags, update } from "longshot/game";
import player from "longshot/player";
import log from "longshot/log";
import { REQUEST, Request } from "./request.ts";

// A leftover time of the dream world's boss rush, written again by the game each time it is used.
const FLAG = "DreamWorld_BossrushResultMilliSecond_02";
const request = new Request();
let now = 0;

update.on((f) => {
  now += f.dt;
  if (!flags.has(FLAG)) return;
  const value = flags.get(FLAG);
  const life = player.state()?.life ?? null;
  // Refused (false) out of play, in a scene, a menu or a load: asked again at the next frame.
  if (request.step(now, value, life) && player.kill() && request.taken(value)) log.info(`Another player died: Link falls (${value - REQUEST})`);
});
