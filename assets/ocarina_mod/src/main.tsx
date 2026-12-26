// Ocarina automatique: the ocarina out and ZL held (the game's song sheet), the D-pad chooses a learned song and plays it.
import { flags, songPlayed, state, update } from "longshot/game";
import { pad } from "longshot/input";
import log from "longshot/log";
import { Box, Icon, Text, mount, styles } from "longshot/ui";
import { AutoPlayer, OcarinaOut, type View } from "./player.ts";
import { SONGS } from "./songs.ts";

const s = styles({
  panel: { flexDirection: "column", alignItems: "center", gap: 6, background: "#101418e0", borderRadius: 12,
    padding: { left: 24, right: 24, top: 14, bottom: 14 } },
  row: { flexDirection: "row", alignItems: "center", justifyContent: "center", gap: 14 },
  name: { color: "#ffffff", fontSize: 28, fontWeight: "bold" },
  hint: { color: "#d8dde2", fontSize: 18 },
  icon: { size: { width: 22, height: 22 }, color: "#f2cf6b" },
});

// Longshot plays the notes itself, past what a mod presses, in N64 / GameCube and for a note given a button of its own
// (host/nn_hid.c, oc_pad_word). Every other remapping is before the mod: it presses the game's buttons, not the pad's.
const FAILED = [
  "Le jeu n'a pas reconnu le chant. Dans Longshot (touche Inser, Commandes), mets « Commandes de l'ocarina » sur « Switch 2 »,",
  "et laisse vides les lignes « Note d'ocarina » de la page Assignations.",
];

function Panel({ view }: { view: View }) {
  if (view.kind === "hidden") return null;
  if (view.kind === "none") return <Box style={s.panel}><Text style={s.hint}>Aucun chant appris à jouer.</Text></Box>;
  if (view.kind === "failed") return <Box style={s.panel}>{FAILED.map((line) => <Text style={s.hint}>{line}</Text>)}</Box>;
  if (view.kind === "playing") return (
    <Box style={s.panel}><Text style={s.name}>{view.name}</Text><Text style={s.hint}>Lecture automatique…</Text></Box>
  );
  return (
    <Box style={s.panel}>
      <Box style={s.row}>
        <Icon name="arrow-left" style={s.icon} />
        <Text style={s.name}>{view.name}</Text>
        <Icon name="arrow-right" style={s.icon} />
      </Box>
      <Box style={s.row}>
        <Text style={s.hint}>{`${view.at} / ${view.count}   Croix directionnelle`}</Text>
        <Icon name="arrow-down" style={s.icon} />
        <Text style={s.hint}>jouer</Text>
      </Box>
    </Box>
  );
}

// The game hides its own HUD while the ocarina is out.
// Above the wheel of songs, the only free strip: of 1080 lines, the wheel starts at 155 (Ocarina_00.buil), the score fills
// the lower half and the line of help the bottom.
const root = mount(<Panel view={{ kind: "hidden" }} />, { surface: "hud", region: "top", margin: 16, id: "ocarina", title: "Ocarina automatique", hideWithGame: false });
const ocarina = new OcarinaOut();
const player = new AutoPlayer();
let now = 0;
let shown = "";
let filter: { off(): void } | null = null;

const learned = () => SONGS.filter((x) => flags.has(x.flag) && flags.get(x.flag) === 1);

songPlayed.on((e) => {
  if (player.plays) log.info(`The game heard ${e.song}`);
  player.recognised();
});

update.on((f) => {
  now += f.dt;
  const mode = state().mode;
  const b = pad.state().buttons;
  // (the song sheet may pause the game)
  ocarina.step(now, b, mode === "movie" || (mode === "paused" && ocarina.out));
  player.step(now, b, ocarina.out, learned);
  if (player.started) log.info(`Plays ${player.started.id}`);
  if (player.failed) log.warn(`${player.failed.id} was not recognised`);

  if (player.plays || player.hidesDpad) {
    filter ??= pad.intercept((draft) => {
      const d = draft.buttons;
      if (player.hidesDpad) d.dpadLeft = d.dpadRight = d.dpadDown = d.dpadUp = false;
      if (player.hidesSheet) d.zl = false;
      if (!player.plays) return;
      d.a = d.x = d.y = d.l = d.r = false;
      const note = player.note(now);
      if (note) d[note] = true;
    });
  } else if (filter) {
    filter.off();
    filter = null;
  }

  const view = player.view(now);
  const key = JSON.stringify(view);
  if (key !== shown) {
    shown = key;
    root.update(<Panel view={view} />);
  }
});
