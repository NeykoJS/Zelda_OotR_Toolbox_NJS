// The twelve songs that always have the same notes (the Scarecrow's is the player's own), in the songbook's order.

/** The game's note buttons, low to high: L, R, A, Y, X. */
export type Note = "l" | "r" | "a" | "y" | "x";
export interface Song { id: string; flag: string; name: string; notes: readonly Note[] }

const song = (id: string, actor: string, name: string, notes: string): Song =>
  ({ id, flag: `IsGet.Item_Melody_${actor}`, name, notes: [...notes.toLowerCase()] as Note[] });

export const SONGS: readonly Song[] = [
  song("zeldasLullaby", "ZeldaLullaby", "Berceuse de Zelda", "YXAYXA"),
  song("eponasSong", "EponaSong", "Chant d'Epona", "XYAXYA"),
  song("sariasSong", "SariaSong", "Chant de Saria", "RAYRAY"),
  song("sunsSong", "SunSong", "Chant du soleil", "ARXARX"),
  song("songOfTime", "TimeSong", "Chant du temps", "ALRALR"),
  song("songOfStorms", "StormSong", "Chant des tempêtes", "LRXLRX"),
  song("minuetOfForest", "ForestMinuet", "Menuet des bois", "LXYAYA"),
  song("boleroOfFire", "FireBolero", "Boléro du feu", "RLRLARAR"),
  song("serenadeOfWater", "WaterSerenade", "Sérénade de l'eau", "LRAAY"),
  song("requiemOfSpirit", "SpiritRequiem", "Requiem des esprits", "LRLARL"),
  song("nocturneOfShadow", "ShadowNocturne", "Nocturne de l'ombre", "YAALYAR"),
  song("preludeOfLight", "LightPrelude", "Prélude de la lumière", "XAXAYX"),
];
