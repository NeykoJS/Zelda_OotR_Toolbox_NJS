# OoT Remake Toolbox

**English** · [Français](README.fr.md)

Randomizer, interactive map and Archipelago for the remake of *The Legend of Zelda: Ocarina of Time*, played on PC with [Longshot](https://longshot.magicbean.dev/).

![The Toolbox home page](docs/captures/en/home.webp)

- **Solo randomizer**: four presets, from 168 to 1017 checks.
- **Archipelago**: makes the files for the host, connects to the server, sends and receives items while you play.
- **DeathLink**: if you choose it for an Archipelago game, a player's death is shared with everyone who turned it on.
- **Tracker**: the map follows Link and shows what is available, blocked or already done. **All of Hyrule** shows every zone at once.
- **In-game minimap**: the checks left are drawn right on it (F9 hides them).
- **In-game notifications**: items found, sent and received show up over the game, along with what came while you were away.
- **Playthroughs**: each one keeps its own seed and saves.
- **Quality of life**: Turbo A, Skip with X and automatic ocarina, turned on from the **Mods** page.

The interface is in English and French. Windows 10 or 11, 64-bit.

**Contents**: [Installation](#installation) · [The pages](#the-pages) · [While you play](#while-you-play) · [Updating](#updating) · [Good to know](#good-to-know) · [Building](#building) · [License](#license)

**The pages**: [Home](#home) · [Setup](#setup) · [Playthroughs](#playthroughs) · [Mods](#mods) · [Tracker](#tracker) · [New seed](#new-seed) · [Archipelago](#archipelago) · [Help](#help)

## Installation

You need your own copy of the game: a single `.nup` file that holds the game **and** its v131072 update. This project provides neither the game, nor keys, nor a link to get it.

1. Download **Zelda-portable.zip** from the [Releases](https://github.com/NeykoJS/Zelda_OotR_Toolbox_NJS/releases) and extract it wherever you like, outside “Program Files”.
2. Put your `.nup` file in the `GAME` folder.
3. Open **OoT Remake Toolbox.exe** and click **Set up Longshot**.
4. In Longshot, create a profile, choose the file in the `GAME` folder, then start building version **4.2.0**. It takes about ten minutes, only once.
5. Come back to the Toolbox: it has found Longshot on its own. Click **Launch the game**, or create a seed in **New seed**.

```
Zelda portable\
  OoT Remake Toolbox.exe
  GAME\                 your .nup file
  Longshot\             the Longshot launcher, already in portable mode
```

Windows may show a warning the first time, because neither the Toolbox nor Longshot is signed. The SHA-256 of each download is given with every release.

You can move the whole folder. Do not share it once you have used it: it then holds files taken from your game.

## The pages

The bar at the top leads to the eight pages. On the right, a light tells you whether the game is ready.

The Toolbox follows the language of Windows the first time: French if Windows is in French, English otherwise. You can change it at any time in **Setup**. The game and the seeds are the same in both languages.

The screenshots come from sample playthroughs. They were taken without the game file: on your PC, the tracker map uses the pictures of your own game, and items show their icons instead of letters.

### Home

The page at the top of this document, to pick up where you left off.

- The active playthrough, its progress and the last session.
- **Launch the game** starts Longshot with this playthrough, **Open the tracker** shows the map.
- The suggested next check: a place you can reach right now.
- Your other playthroughs, and **+ New playthrough**.
- A message when a new version of the Toolbox exists.

### Setup

![Setup: the Longshot folder, the checks of the installation and the preferences](docs/captures/en/setup.webp)

On the left, the Longshot folder and the state of the installation: Longshot version, `.nup` file, saves, Archipelago client and updates. **Browse** lets you choose another folder.

At the top of the preferences, **Français** and **English** change the language right away.

| Preference | What it does |
| --- | --- |
| In-game notifications | Shows items found, sent and received over the game, and tells you when you are stuck |
| Minimize the Toolbox at launch | It comes back when you quit the game |
| Sound when a check unlocks | A small magic chime tells you that a new place can be reached |
| Checks on the game's minimap | Draws the checks left on the game's minimap (F9 hides them) |
| Map always on top | Keeps the detached map above the game |
| Back up the saves | One copy before each launch, the last 5 are kept |
| Updates at startup | Looks for a new version when the Toolbox opens |
| Test versions | Also offers versions that are not final yet |

### Playthroughs

![Playthroughs: the Standard, Randomizer and Archipelago columns](docs/captures/en/playthroughs.webp)

Each playthrough keeps its own seed and saves. They are sorted in three columns: **Standard** (the game as it is), **Randomizer** (solo seeds) and **Archipelago** (games with other players).

- **Choose** makes a playthrough active: it is the one Longshot will start.
- The **⋯** menu renames the playthrough, opens its folder, verifies it, copies its saves or deletes it.
- **+ New playthrough** creates a standard playthrough, a seed or an Archipelago game, or imports an existing seed.
- **Trash** keeps deleted playthroughs: you can restore them or erase them for good.
- At the bottom, a summary of the active save: hearts, Skulltulas, rupees, items, stones, medallions and songs.

### Mods

![Mods: the installed mods and the quality of life options](docs/captures/en/mods.webp)

The list of Longshot's mods and their state. There is nothing to turn on by hand: the Toolbox puts in place those of the chosen playthrough and stores the others.

**Quality of life** works with every playthrough: these options stay on next to the seed's mod. They are off at first, and Longshot asks for your approval once per mod, when the game starts.

- **Turbo A**: hold A to scroll through dialogue. Voiced scenes keep the pace of the voices.
- **Skip with X**: hold X for a little over a second to skip a scene. Some ask for a second press.
- **Automatic ocarina**: with the ocarina out, hold ZL (L2 or LT) to open the song list. Left and right on the D-pad choose a song you have learned, down plays it. B stops. Buttons you remapped in Longshot are followed, but the ocarina controls must stay on “Switch 2” and the ocarina note lines must stay empty.

**Without randomizer** is for standard playthroughs: skippable intro (one early scene, not the tapestry) and chests without cutscene. This mod, OoT_QoL, is set aside with a seed and put back with a standard playthrough. Close the game before clicking **Update the settings**. For a seed, these choices are made in **New seed**.

### Tracker

![Tracker: the map of Kakariko Village and the list of checks](docs/captures/en/tracker.webp)

The map shows the checks of the zone, and the list explains what is missing for each one. The tracker never shows what a place contains, unless an Archipelago hint has already told you.

| On the map | Meaning |
| --- | --- |
| Green dot | Available now |
| Grey dot | Blocked, something is missing |
| Ring | Already done |
| Moon | Only at night |
| Pink star | An Archipelago hint speaks of this place |

- **Follow Link** changes zone and floor with him, **All of Hyrule** shows every zone at once.
- Signs name the ways out of a zone and how many checks are available there, even where the game's map says nothing, such as Lon Lon Ranch in the middle of Hyrule Field.
- The **Checks**, **Inventory** and **Keys** tabs separate the places, your items and the dungeon keys.
- The search field and the **All**, **Available**, **Blocked** and **Done** filters shorten the list.
- Click the name of a check to make it your goal: the Toolbox tells you what you need.
- **What blocks you** tells how many checks each missing item would unlock.
- Checks are ticked on their own while you play. You can also tick one by hand, after a confirmation. In an Archipelago game it is sent to the other players at once, and cannot be taken back.
- **Detach the map** opens it in its own window.
- **Spoiler…** opens the file that gives the solution of the seed, only after a confirmation.

![All of Hyrule: every zone at once, with the stars of two Archipelago hints](docs/captures/en/all-of-hyrule.webp)

### New seed

![New solo seed: the presets and the settings](docs/captures/en/new-seed-solo.webp)

Choose **Solo randomizer** or **Archipelago**, start from a preset, then change what you want.

| Preset | Checks | Solo | Archipelago |
| --- | --- | --- | --- |
| Default | 168 | Suggested | |
| 100% | 369 | Yes | |
| 100%+ | 429 | Yes | |
| Archipelago | 369 | | Suggested |
| Archipelago+ | 429 | | Yes |
| Everything shuffled | 1017 | Yes | Yes |

The settings are sorted by category: **Logic**, **World**, **Goal**, **Items**, **Dungeons**, **Souls** and **Quality of life**. A click moves to the next value, a right click goes back to the previous one.

**Copy code** and **Paste code** share your settings with a friend, **Import a YAML** takes an Archipelago file, and **Random seed** draws another seed with the same settings.

![New seed in Archipelago mode](docs/captures/en/new-seed-archipelago.webp)

In Archipelago mode, one more category holds your player name and the options shared by every game. **Create the files** prepares what to send to the host.

![New seed: the DeathLink setting, turned on](docs/captures/en/deathlink.webp)

**DeathLink** has its own entry, in Archipelago mode only. It is off by default and is set when the game is created: it cannot be changed afterwards.

![Animation shown while a seed is made](docs/captures/en/seed-creation.webp)

In solo, **Create the seed** starts the work. The animation follows the progress, and **Hide** hides it without stopping anything.

### Archipelago

![Archipelago: the connection, the players and the feed](docs/captures/en/archipelago.webp)

To play with others, each in their own world, with items shuffled between everyone.

1. In **New seed**, choose **Archipelago**, then **Create the files**, and send them to the host.
2. Once the host has generated the game and put it online, download your `.aprmk` patch from the room page (**Download Patch File**).
3. Drag it into the **Archipelago** page: the server address and the player name fill in.
4. Connect, launch the game and load the save of this playthrough. Received items only arrive once the save is loaded.

For a new game, the host takes the `oot_remake.apworld` file of the latest version, and everyone who plays the remake has Toolbox 1.3.0 or newer. A game already started goes on without doing anything again. DeathLink needs Toolbox 1.5.0 or newer for the host and for everyone who turns it on.

- **Players** shows everyone's progress and who is online.
- **Anti-softlock** sends again the items that did not arrive and verifies that your game matches the one on the server.
- **Feed** lists the items sent and received, with a field for chat and commands.
- **Hints** asks where an item is, for points earned by doing checks. The server's answer appears there, and the places of your world that a hint speaks of shine on the map.
- **Last absence** shows again what your friends found for you while you were away.

![Hints tab of the Archipelago page](docs/captures/en/archipelago-hints.webp)

![Last absence: the items received while you were away](docs/captures/en/last-absence.webp)

#### DeathLink

When a player dies, everyone who turned it on dies too.

- A bottled fairy saves Link as usual, and his death is then not sent.
- During a scene, a dialogue or a menu, a friend's death waits until you control Link again.
- **DeathLink on** is shown next to the connection when your game has it.
- Longshot asks once to allow the small “Toolbox: DeathLink” mod, when the game starts.

### Help

![Help: the guides and the frequent questions](docs/captures/en/help.webp)

Three short guides (**Your first seed**, **Play with friends**, **Read the map**) and the answers to frequent questions.

## While you play

![Notifications: item sent, important item, item found, you are stuck, DeathLink and while you were away](docs/captures/en/notifications.webp)

Notifications show up over the game when an item is found, sent or received, with the place and the number of checks unlocked.

- **Important**: a gold card for an Archipelago item that really matters for the rest of the game.
- **You are stuck**: no check is available any more. The card names the item that would open the most places, never where it is.
- **While you were away**: back in an Archipelago game, one card sums up the items received.
- **DeathLink**: says who died, and that Link dies too.

The checks left are also drawn on the game's minimap. **F9** hides them or shows them again.

## Updating

When it starts, the Toolbox asks GitHub whether a new version exists, and says so on the home page. You can also click **Updates** in **Setup**. There is no need to rebuild the portable folder:

1. Download **OoT.Remake.Toolbox.exe** alone from the [Releases](https://github.com/NeykoJS/Zelda_OotR_Toolbox_NJS/releases).
2. Close the Toolbox and delete the old exe.
3. Put the new one in the same place. You can rename it “OoT Remake Toolbox.exe”.

Longshot, the game, the playthroughs, the saves and the settings do not change. Keep the `data`, `Parties` (your playthroughs), `GAME` and `Longshot` folders next to the exe. A seed already made stays as it is.

This check sends nothing about you, your PC or your playthrough: GitHub only sees a connection, as for a web page. You can turn it off in **Setup** (“Updates at startup”), and the Toolbox works without internet.

## Good to know

The Toolbox is made for Longshot 4.2.0.

To draw the checks on the minimap, the Toolbox reads the picture of the game on the screen. For a zone it does not recognise, it keeps a small picture of the corner of the game in `data\app\minimap`, on your PC only. Report a problem in the [Issues](https://github.com/NeykoJS/Zelda_OotR_Toolbox_NJS/issues), without attaching any game file.

## Building

```
cargo test
cargo build --release
```

On Windows, `build.ps1` uses llvm-mingw. From Linux: `cargo build --release --target x86_64-pc-windows-gnu`, with mingw-w64.

## License

[MIT](LICENSE), except for what is listed in [CREDITS.md](CREDITS.md). This project is based on [OotrR](https://github.com/Mozencaz/OotrR) by Mozencaz. The code was written with the help of an AI (Claude).

Fan project, not affiliated with Nintendo.
