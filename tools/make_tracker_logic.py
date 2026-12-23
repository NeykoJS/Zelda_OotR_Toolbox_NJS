"""Builds data/tables/tracker_logic.json and data/tables/map_pins.json from a checkout of
Mozencaz/OotrR (read as text and JSON only, nothing is imported or run).

    python tools/make_tracker_logic.py <checkout> <this repository>

The tracker needs the newest in-game findings of OotrR (access of the chests the remake adds,
places of the checks inside shops, houses and grottos). The generator keeps its own logic."""
import ast, json, re, sys
from pathlib import Path

src, here = Path(sys.argv[1]) / 'src/oot_rando', Path(sys.argv[2])


def tables(path, names):
    """The literal tables of a module, constants of the module resolved."""
    env, out = {}, {}
    class Sub(ast.NodeTransformer):
        def visit_Name(self, node):
            return ast.parse(repr(env[node.id]), mode='eval').body if node.id in env else node
    for node in ast.parse(path.read_text(encoding='utf-8')).body:
        if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name):
            try:
                env[node.targets[0].id] = ast.literal_eval(Sub().visit(node.value))
            except (ValueError, KeyError, TypeError):
                # Tables written with tuple(f'…{i}' for i in range(…)): nothing else is allowed.
                if node.targets[0].id in names:
                    env[node.targets[0].id] = eval(compile(ast.Expression(Sub().visit(node.value)), str(path), 'eval'),
                                                   {'__builtins__': {}, 'tuple': tuple, 'range': range})
    for n in names:
        out[n] = env[n]
    return out


world = tables(src / 'game/remake_world.py', ['CHEST_RULE_EVENTS', 'OOTRR_CHEST_EVENTS', 'KNOWN_CHEST_LOCATIONS', 'SAME_CHESTS'])
extra = tables(src / 'game/extra_sources.py', ['KNOWN_SOURCE_LOCATIONS', 'LABEL_LOCATIONS', 'LABEL_RULES', 'GROUP_LABEL_EVENTS', 'N64_POTS', 'N64_POT_REGIONS'])
new = json.loads((src / 'logic/world/remake.json').read_text(encoding='utf-8'))
nodes = {g: [l] for g, l in {**extra['KNOWN_SOURCE_LOCATIONS'], **world['KNOWN_CHEST_LOCATIONS']}.items()}
nodes.update({g: list(l) for g, l in extra['N64_POTS'].items()})
nodes.update({g: ['Region|' + r] for g, r in extra['N64_POT_REGIONS'].items()})
nodes.update({g: ['Souls|' + e] for g, e in {**world['OOTRR_CHEST_EVENTS'], **world['CHEST_RULE_EVENTS']}.items()})
strip = lambda section: {k: v['rule'] for k, v in new[section].items()}
helpers = json.loads((src / 'logic/world/helpers.json').read_text(encoding='utf-8'))
out = {
    'source': 'Mozencaz/OotrR 2d792fd (13 Dec 2026)',
    'helpers': {**{k: helpers[k] for k in ('can_call_scarecrow', 'Scarecrow', 'Distant_Scarecrow')}, **strip('helpers')}, 'location_rules': strip('location_rules'), 'exit_rules': strip('exit_rules'),
    'events': {r: {e: v['rule'] for e, v in ev.items()} for r, ev in new['events'].items()},
    'location_regions': {l: [v['from'], v['to']] for l, v in new['location_regions'].items()},
    'nodes': dict(sorted(nodes.items())),
    'same_chests': world['SAME_CHESTS'],
    'label_locations': [[p, list(l)] for p, l in extra['LABEL_LOCATIONS']],
    'label_rules': [list(r) for r in extra['LABEL_RULES']],
    'label_guards': [list(r) for r in extra['GROUP_LABEL_EVENTS']],
}
# OotrR leaves the child's crater out of its shuffle, but the 100 % game has checks there: the
# crate by the summit entrance and the bean patch (Bolero of Fire) are for child Link only.
SUMMIT = 'Death Mountain Summit'
out['location_regions'].update({'DMC GS Crate': ['DMC Upper Local', SUMMIT], 'DMC GS Bean Patch': ['DMC Central Local', SUMMIT]})
out['location_rules'].update({
    'DMC GS Bean Patch': 'is_child and can_play(Bolero_of_Fire) and has_bottle and can_child_attack',
    'DMC Deku Scrub': 'can_stun_deku',
})
# What the shelves the seed left alone still ask for (auto_tracker.rs, shelf_members).
out['events']['Root'] = {'Shelf Adult Wallet': 'Progressive_Wallet', 'Shelf Giant Wallet': '(Progressive_Wallet, 2)',
                         'Shelf Bottle': 'has_bottle', 'Shelf Bombchus': 'found_bombchus'}
# The other underwater chest of the well: the water goes down with Zelda's Lullaby.
out['nodes']['BottomOfTheWell#12988877782812797760'] = ['Bottom of the Well Underwater Left Chest']
# The chest past Dead Hand's hall (room 11) has no rule in OotrR: it lies between the Lens of Truth
# chest and the hidden one, so it asks for what both ask. Never shown as possible too early.
out['nodes']['BottomOfTheWell#6064359710907908886'] = ['Bottom of the Well Lens of Truth Chest', 'Bottom of the Well Invisible Chest']
# Places whose grotto or object was read in the game's own maps (23 Dec 2026). A grotto the Song of Storms opens
# has an anchor « HidingHoleCoverDisappearStrom_SafePosition » beside it; a cover without one is a rock to blow up.
# The bomb grotto of the meadow also has Song of Time blocks before its chest; the grotto of the Domain has a rock
# in the game and a storm in the logic, so it asks for both.
for region, events in {
    'Sacred Forest Meadow': {'SFM Bomb Grotto Chest Open': 'can_blast_or_smash and can_play(Song_of_Time)'},
    'Zora River': {'ZR Soft Soil Skulltula': 'can_plant_bugs and can_child_attack'},
    'Zoras Domain': {'ZD Grotto Rock': 'can_blast_or_smash'},
    'Hyrule Field': {'HF South Woods Skulltula': 'can_blast_or_smash and (can_use(Boomerang) or can_use(Hookshot))', 'HF Southeast Tree Skulltula': 'can_bonk and (is_adult or can_child_attack)'},
    'Lake Hylia': {'LH Crawlspace Skulltula': 'is_child and can_child_attack'},
}.items():
    out['events'].setdefault(region, {}).update(events)
# South woods: on a web in the grotto south of the ranch. Southeast tree: in a tree to roll into. Crawlspace: child only.
# The hidden chest of the valley is one only the Lens of Truth shows. The grotto of the fortress has no cover at all.
out['nodes'].update({
    'HyruleField#gs#12007978132755687032': ['Souls|HF South Woods Skulltula'],
    'HyruleField#gs#2177746409373494991': ['Souls|HF Southeast Tree Skulltula'],
    'HyruleField#gs#8655370827943125875': ['Souls|LH Crawlspace Skulltula'],
    'GerudoValley#18413589940135955604': ['Souls|GV Storms Grotto Hidden Chest Reach'],
    'BottomOfTheWell#874970148260328653': ['Souls|Well Beamos Pitfall Room Chest Reach'],
    'GerudoFortress#pots#12401477347800941236': ['Region|GF Entrances Behind Crates'],
})
for rule in out['label_rules']:
    rule[1:] = {'^ZD Grotto Rupee \\d$': ['ZD Storms Grotto', 'ZD Grotto Rock'],
                '^SFM Bomb Grotto Chest$': ['Sacred Forest Meadow', 'SFM Bomb Grotto Chest Open'],
                '^Fortress Grotto Chest$': ['GF Entrances Behind Crates', None]}.get(rule[0], rule[1:])
# Checks the generator only ties to all the places of their kind on the map (safe to place items, but
# they stayed « blocked » until Link could do every one of them): their own place, by their name.
# A check whose place is in doubt keeps the whole group.
for region, events in {
    'Hyrule Field': {'HF Adult Crates': 'is_adult and can_break_crate', 'HF Child Crates': 'is_child and can_break_crate',
                     'HF Adult Storms Crates': 'is_adult and can_break_crate and can_open_storm_grotto'},
    'Kakariko Village': {'Kak Child Crates': 'is_child and can_break_crate'},
    # The hives hang in the cave between the Skulltula house and the windmill (x -4, z 68), not in the open
    # one behind the potion shop (its chest: x -42, z 11): its rock has to be blown up.
    'Kak Redead Grotto': {'Kak Child Hives': 'is_child and can_break_lower_beehive', 'Kak Adult Hives': 'is_adult and can_break_lower_beehive'},
    'Gerudo Fortress': {'GF Adult Crates': 'is_adult and can_break_crate',
                        'GF Adult Inside Crates': 'is_adult and can_break_crate and (has_gerudo_membership or Bow or Hookshot or Hover_Boots)'},
}.items():
    out['events'].setdefault(region, {}).update(events)
OWN_PLACES = {
    'KokiriForest#gs#7116603238806634901': ['KF GS House of Twins'],  # KF GS Twins House (adult)
    'LostWood#gs#17796658857969527112': ['LW GS Bean Patch Near Theater'],  # LW GS Bean Patch Near Deku Theater (child)
    'LostWood#gs#4335656213162247230': ['LW GS Above Theater'],  # LW GS Bean Pad Near Deku Theater
    'KakarikoVillage#gs#14107117960174262321': ['Kak GS House Under Construction'],  # Kak GS Construction (child)
    'KakarikoVillage#gs#15118290503807073158': ['Kak GS Watchtower'],  # Kak GS Tower Ladder (child)
    'KakarikoVillage#gs#11629189455828560791': ['Kak GS Near Gate Guard'],  # Kak GS Behind Bazaar (child)
    'KakarikoVillage#gs#3310819903461047792': ['Kak GS Above Impas House'],  # Kak GS Wall Behind Cow (adult)
    'DeathMountainTrail#gs#351345377871782696': ['DMT GS Near Kak'],  # DMT GS Early Bombable Wall
    'DeathMountainTrail#gs#17669199296215821346': ['DMT GS Above Dodongos Cavern'],  # DMT GS Outside Goron City (adult)
    'DeathMountainTrail#gs#832677387023638406': ['DMT GS Falling Rocks Path'],  # DMT GS Path to DMC (adult)
    'GoronCity#gs#18139423190738716302': ['GC GS Center Platform'],  # GC GS Central Platform (adult)
    'ZoraRiver#gs#8695975724114049706': ['ZR GS Ladder'],  # ZR GS Base of Waterfall (child)
    'ZoraRiver#gs#12370559827741970774': ['Souls|ZR Soft Soil Skulltula'],  # ZR GS Bean Patch (child)
    'ZoraFountain#gs#7152962033963346563': ['ZF GS Above the Log'],  # ZF GS Right of Jabu Jabu (child)
    'ZoraFountain#gs#9537398183107003742': ['ZF GS Hidden Cave'],  # ZR GS Hidden Cave
    'GerudoValley#gs#13584527502619061465': ['GV GS Behind Tent'],  # GV GS Tent (adult)
    'DodongoCavern#gs#4565265801822094851': ['Dodongos Cavern GS Alcove Above Stairs', 'Dodongos Cavern GS Vines Above Stairs'],  # DC GS Upper Room Near Elevator
    'DodongoCavern#gs#8470399761714006011': ['Dodongos Cavern GS Alcove Above Stairs', 'Dodongos Cavern GS Vines Above Stairs'],  # DC GS Wall Above Staircase
    'GerudoTrainingGround#2436665354602612279': ['Gerudo Training Ground Lobby Left Chest', 'Gerudo Training Ground Lobby Right Chest'],  # GTG Lobby Chest
    'InsideGanonCastle#7461796063704896255': ['Ganons Castle Light Trial First Left Chest'],  # Ganon's Castle Light Chest 1
    'InsideGanonCastle#14046623154429024571': ['Ganons Castle Light Trial First Left Chest'],  # Ganon's Castle Light Chest 2
    'InsideGanonCastle#1029712040059298120': ['Ganons Castle Light Trial First Left Chest'],  # Ganon's Castle Light Chest 4
    'HyruleField#crates#12081469056021144650': ['Souls|HF Adult Crates'],  # HF Outside Northwest Storms Grotto Crate (adult)
    'HyruleField#crates#4947448008209653397': ['Souls|HF Adult Crates'],  # HF Outside East Pond Grotto Crate (adult)
    'HyruleField#crates#4115284299259285529': ['Souls|HF Child Crates'],  # HF Outside Northwest Storms Grotto Crate (child)
    'HyruleField#crates#4706627579492125828': ['Souls|HF Adult Storms Crates'],  # HF Northwest Storms Grotto Crate 2 (adult)
    'HyruleField#crates#13942975907881711341': ['Souls|HF Adult Storms Crates'],  # HF Northwest Storms Grotto Crate 3 (adult)
    'HyruleField#crates#14654205574115276454': ['Adult|HF Southeast Grotto Chest', 'Souls|HF Adult Crates'],  # HF South East Pond Grotto Crate (adult)
    'HyruleField#gs#9047381233010434881': ['Adult|HF Southeast Grotto Chest', 'Souls|HF Adult Crates'],  # HF GS Southeast Pond Grotto (adult): inside that crate
    'HyruleCastle#crates#5862372604076992768': ['HC Zeldas Letter'],  # HC Store Room Crate 1
    'HyruleCastle#crates#5507607260679107783': ['HC Zeldas Letter'],  # HC Store Room Crate 2
    'KakarikoVillage#beehives#14822820938445509245': ['Souls|Kak Child Hives'],  # KaK Skullhouse Grotto Hive 1 (child)
    'KakarikoVillage#beehives#313487388078450371': ['Souls|Kak Adult Hives'],  # KaK Skullhouse Grotto Hive 1 (adult)
    'KakarikoVillage#beehives#6909031777249284340': ['Souls|Kak Child Hives'],  # KaK Skullhouse Grotto Hive 2 (child)
    'KakarikoVillage#beehives#7122842226382586963': ['Souls|Kak Adult Hives'],  # KaK Skullhouse Grotto Hive 2 (adult)
    'KakarikoVillage#beehives#15036633555144416666': ['Souls|Kak Child Hives'],  # KaK Skullhouse Grotto Hive 3 (child)
    'KakarikoVillage#beehives#11490165347466345300': ['Souls|Kak Adult Hives'],  # KaK Skullhouse Grotto Hive 3 (adult)
    'KakarikoVillage#crates#610633925189690236': ['Souls|Kak Child Crates'],  # Kak Near Windmill Crate (child)
    'GerudoFortress#crates#9507282379367090849': ['Souls|GF Adult Crates'],  # Fortress Crate by Grotto (adult)
    'GerudoFortress#crates#4589862650167016326': ['Souls|GF Adult Inside Crates'],  # Fortress 2nd Floor Outside Crate 1 (adult)
    'GerudoFortress#crates#2299167504535204510': ['Souls|GF Adult Inside Crates'],  # Fortress 2nd Floor Outside Crate 2 (adult)
    'GerudoFortress#crates#8243865802736975992': ['Souls|GF Adult Inside Crates'],  # Fortress Jail 3 Crate 1 (adult)
    'GerudoFortress#crates#4127942712380630686': ['Souls|GF Adult Inside Crates'],  # Fortress Jail 3 Crate 2 (adult)
    'GerudoFortress#crates#16214070848493878572': ['Souls|GF Adult Inside Crates'],  # Fortress Northeastern Hall Crate 1 (adult)
    'GerudoFortress#crates#2651615114908793933': ['Souls|GF Adult Inside Crates'],  # Fortress Northeastern Hall Crate 2 (adult)
    'GerudoFortress#crates#1693186935826757463': ['Souls|GF Adult Inside Crates'],  # Fortress War Room Crate 1 (adult)
    'GerudoFortress#crates#8713486340033920524': ['Souls|GF Adult Inside Crates'],  # Fortress War Room Crate 2 (adult)
}
out['nodes'].update(OWN_PLACES)
(here / 'data/tables/tracker_logic.json').write_text(json.dumps(out, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
pins = json.loads((src / 'tracker/map_pins.json').read_text(encoding='utf-8'))
(here / 'data/tables/map_pins.json').write_text(json.dumps({'source': out['source'], 'pins': pins['pins']}, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
print(len(nodes), 'nodes', len(out['label_rules']), len(out['label_locations']), len(out['label_guards']))
