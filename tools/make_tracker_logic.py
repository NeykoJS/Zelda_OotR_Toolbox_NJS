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
# crate by the summit entrance, the business scrub and the bean patch (Bolero of Fire) are for child Link only.
SUMMIT = 'Death Mountain Summit'
out['location_regions'].update({'DMC GS Crate': ['DMC Upper Local', SUMMIT], 'DMC GS Bean Patch': ['DMC Central Local', SUMMIT],
    'DMC Deku Scrub': ['DMC Ladder Area Nearby', SUMMIT]})
out['location_rules'].update({
    'DMC GS Bean Patch': 'is_child and can_play(Bolero_of_Fire) and has_bottle and can_child_attack',
    'DMC Deku Scrub': 'is_child and can_stun_deku',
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
    'DodongoCavern#gs#4565265801822094851': ['Dodongos Cavern GS Alcove Above Stairs'],  # DC GS Upper Room Near Elevator
    'DodongoCavern#gs#8470399761714006011': ['Dodongos Cavern GS Vines Above Stairs'],  # DC GS Wall Above Staircase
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
# Read in the game's maps (23 Dec 2026): the first door of the Forest Temple, right after the entrance room, has a
# chain lock too, so its five keys are worn one door earlier than on the N64; the hammer door of the Fire Temple has one.
out['exit_rules'].update({
    # The ice before the shop of the frozen domain (Obj_RedIce_A_03) is scenery: no AI, no reaction, no fire melts
    # it. The thawed domain, without that ice, is the map loaded once the quest of the Water Sage is complete
    # (Sequence_IsAlternative_ZoraDomainAdult = adult and SageOfWater_IsCompleted_Exp). Seen shut in trial seed B.
    'Zoras Domain -> ZD Shop': "is_child or 'Water Temple Clear'",
    'Forest Temple Lobby -> Forest Temple Central Area': '(Small_Key_Forest_Temple, 1) and (can_adult_attack or can_child_attack or Nuts)',
    'Forest Temple Central Area -> Forest Temple Block Push Room': '(Small_Key_Forest_Temple, 2)',
    'Forest Temple Block Push Room -> Forest Temple Straightened Hall': 'Progressive_Strength_Upgrade and (Small_Key_Forest_Temple, 3) and can_use(Bow)',
    'Forest Temple Block Push Room -> Forest Temple Bow Region': 'Progressive_Strength_Upgrade and (Small_Key_Forest_Temple, 4) and has_adult_sword',
    'Fire Temple Lower -> Fire Temple Lower Locked Door': '(Small_Key_Fire_Temple, 8) and can_use(Megaton_Hammer)',
})
# The pots, rocks, trees, rupees and skulltulas the generator still ties to all their map: their own place, from the
# room and the objects around them. Between two likely places, the one that asks for more. « Storms Grotto » of Death
# Mountain: its cover has the Song of Storms anchor. The temple keys come with the regions (auto_tracker.rs).
for region, events in {
    'Hyrule Field': {'HF Trees Rollable': 'can_bonk', 'HF Ranch Grotto Pots': 'is_child and can_blast_or_smash'},
    'Lake Hylia': {'LH Trees Rollable': 'can_bonk'},
    'Hyrule Castle Grounds': {'HC Trees Rollable': 'can_bonk'},
    'Kakariko Village': {'Kak Trees Rollable': 'can_bonk'},
    'Kokiri Forest': {'KF Trees Rollable': 'can_bonk'},
    'Market': {'Market Trees Rollable': 'can_bonk'},
    'Zora River': {'ZR River Rupees Reach': 'can_dive or can_use(Iron_Boots)'},
    'DMC Upper Local': {'DMC Gossip Rocks Reach': 'can_blast_or_smash'},
    'Shadow Temple Boat': {'Shadow Boat Scarecrow Reach': 'can_use(Distant_Scarecrow) and can_use(Longshot)'},
    'Water Temple Lowered Water Levels': {'WT Hookshot at Low Water': 'can_use(Hookshot)'},
    'Water Temple Cracked Wall': {'WT East Cracked Room Open': 'can_blast_or_smash'},
    'Wasteland Near Colossus': {'Wasteland Child Crate': 'is_child and can_break_crate'},
    'Fire Temple Lower Locked Door': {'FiT Boss Key Loop Rock Breakable': 'can_use(Megaton_Hammer)'},
}.items():
    out['events'].setdefault(region, {}).update(events)
out['nodes'].update({
    'KakarikoVillage#pots#4262639976510329423': ['Adult|Region|Kakariko Village'],  # KaK Near Potion Shop Pot 1 (adult)
    'KakarikoVillage#pots#7120300037202526714': ['Adult|Region|Kakariko Village'],  # KaK Near Potion Shop Pot 2 (adult)
    'BottomOfTheWell#pots#14099813182838914319': ['Region|Bottom of the Well Main Area'],  # Well Above Water Moat Pot 1
    'BottomOfTheWell#pots#5265023541749704555': ['Region|Bottom of the Well Main Area'],  # Well Basement Ladder Climb Pot
    'BottomOfTheWell#pots#10235645789362510550': ['Region|Bottom of the Well Main Area'],  # Well Basement Pot
    'BottomOfTheWell#pots#13474828754365101442': ['Region|Bottom of the Well Main Area', 'Souls|Well Water Drained'],  # Well Under Water Moat Pot 1
    'BottomOfTheWell#pots#17838185570985597937': ['Region|Bottom of the Well Main Area', 'Souls|Well Water Drained'],  # Well Underwater Front Pool Pot 1
    'BottomOfTheWell#pots#9098987026005330221': ['Region|Bottom of the Well Main Area', 'Souls|Well Water Drained'],  # Well Underwater Front Pool Pot 2
    'BottomOfTheWell#pots#11422150025867601433': ['Region|Bottom of the Well Main Area', 'Souls|Well Water Drained'],  # Well Underwater Rear Crawlspace Pot
    'BottomOfTheWell#pots#2443543311722520559': ['Region|Bottom of the Well Behind Fake Walls'],  # Well Center Skulltula Pot 1
    'BottomOfTheWell#pots#2092886772595448761': ['Region|Bottom of the Well Behind Fake Walls'],  # Well Center Skulltula Pot 2
    'BottomOfTheWell#pots#4004629137260820818': ['Region|Bottom of the Well Behind Fake Walls'],  # Well Hidden Scrub Pot 1
    'BottomOfTheWell#pots#3525219158873909075': ['Region|Bottom of the Well Behind Fake Walls'],  # Well Hidden Scrub Pot 2
    'BottomOfTheWell#pots#5777989807578063864': ['Region|Bottom of the Well Behind Locked Doors'],  # Well Center Left Room Pot
    'BottomOfTheWell#pots#8650410172248468465': ['Region|Bottom of the Well Behind Locked Doors'],  # Well Coffin Room Left Coffin Pot
    'BottomOfTheWell#pots#3704217652444280802': ['Region|Bottom of the Well Behind Locked Doors'],  # Well Likelike Room Pot
    'BottomOfTheWell#pots#2976328581859030383': ['Bottom of the Well Lens of Truth Chest'],  # Well Hall After Deadhand Pot 1
    'BottomOfTheWell#pots#5999281521813032298': ['Bottom of the Well Lens of Truth Chest'],  # Well Hall After Deadhand Pot 2
    'BottomOfTheWell#pots#18305487040364591494': ['Bottom of the Well Lens of Truth Chest'],  # Well Hall After Deadhand Pot 3
    'BottomOfTheWell#gs#7460556442932201772': ['Bottom of the Well GS West Inner Room'],  # Well GS Center Left Room
    'BottomOfTheWell#gs#12165938013608963606': ['Bottom of the Well GS East Inner Room'],  # Well GS Center Right Room
    'BottomOfTheWell#gs#3889761319471426870': ['Bottom of the Well GS Like Like Cage'],  # Well GS Likelike Room
    'DeathMountainCrater#pots#11571574743199210991': ['Adult|Region|DMC Lower Nearby'],  # DMC Outside GC Pot (adult)
    'DeathMountainCrater#rocks#1926142912245196445': ['Adult|Region|DMC Upper Local'],  # DMC Outside Upper Grotto Small Rock 1 (adult)
    'DeathMountainCrater#rocks#8572656032555563605': ['Adult|Region|DMC Upper Local'],  # DMC Small Rock DMT Entrance (adult)
    'DeathMountainCrater#rocks#8740412976381850469': ['Adult|Region|DMC Upper Local'],  # DMC Small Rock Downhill From Upper Grotto (adult)
    'DeathMountainCrater#rocks#5461607116687866226': ['Adult|Region|DMC Fire Temple Entrance'],  # DMC Small Rock FiT Entrance 1 (adult)
    'DeathMountainCrater#rocks#6987338395680713863': ['Adult|Region|DMC Fire Temple Entrance'],  # DMC Small Rock FiT Entrance 2 (adult)
    'DeathMountainCrater#rocks#11298927640547352220': ['Adult|Region|DMC Upper Local', 'Souls|DMC Gossip Rocks Reach'],  # DMC Small Rock Gossip Stone 1 (adult)
    'DeathMountainCrater#rocks#12189550029126530073': ['Adult|Region|DMC Upper Local', 'Souls|DMC Gossip Rocks Reach'],  # DMC Small Rock Gossip Stone 2 (adult)
    'DeathMountainCrater#rocks#8039316352414536735': ['Adult|Region|DMC Upper Grotto'],  # DMC Upper Grotto Small Rock 1 (adult)
    'DeathMountainCrater#rocks#163222268581924143': ['Adult|Region|DMC Upper Grotto'],  # DMC Upper Grotto Small Rock 2 (adult)
    'DeathMountainCrater#rocks#3943721227043271732': ['Adult|Region|DMC Upper Grotto'],  # DMC Upper Grotto Small Rock 3 (adult)
    'DeathMountainCrater#rocks#10254537967204215143': ['Adult|Region|DMC Upper Grotto'],  # DMC Upper Grotto Small Rock 4 (adult)
    'DeathMountainCrater#rocks#10520267131921302353': ['Adult|Region|DMC Upper Grotto'],  # DMC Upper Grotto Small Rock 5 (adult)
    'DeathMountainTrail#free#9972535766636368278': ['Region|DMT Storms Grotto'],  # DMT Storms Grotto Rupee 1
    'DeathMountainTrail#free#6307624256587354938': ['Region|DMT Storms Grotto'],  # DMT Storms Grotto Rupee 2
    'DeathMountainTrail#free#991975198297951915': ['Region|DMT Storms Grotto'],  # DMT Storms Grotto Rupee 3
    'DeathMountainTrail#free#17286901874670360605': ['Region|DMT Storms Grotto'],  # DMT Storms Grotto Rupee 4
    'DeathMountainTrail#free#5008999164523690598': ['Region|DMT Storms Grotto'],  # DMT Storms Grotto Rupee 5
    'DeathMountainTrail#free#12472730518306029279': ['Region|DMT Storms Grotto'],  # DMT Storms Grotto Rupee 6
    'DeathMountainTrail#rocks#327492638871129940': ['Adult|Region|Death Mountain Summit'],  # DMT Path to DMC Small Rock (adult)
    'DeathMountainTrail#rocks#18346525865052973000': ['Child|Region|Death Mountain Summit'],  # DMT Path to DMC Small Rock 1 (child)
    'DeathMountainTrail#rocks#11138816988756551783': ['Child|Region|Death Mountain Summit'],  # DMT Path to DMC Small Rock 2 (child)
    'DeathMountainTrail#rocks#3302088556978088009': ['Child|Region|Death Mountain Summit'],  # DMT Path to DMC Small Rock 3 (child)
    'DeathMountainTrail#rocks#18073597818631342065': ['Child|Region|Death Mountain Summit'],  # DMT Small Rock at Peak 1 (child)
    'DeathMountainTrail#rocks#13595148908038154752': ['Child|Region|Death Mountain Summit'],  # DMT Small Rock at Peak 2 (child)
    'DeathMountainTrail#rocks#12245920151873026789': ['Adult|Region|Death Mountain'],  # DMT Small Rock by DC (adult)
    'DeathMountainTrail#rocks#14939062091580693841': ['Child|Region|Death Mountain'],  # DMT Small Rock by DC (child)
    'DesertColossus#gs#15057756765324812936': ['Colossus GS Tree'],  # Colossus GS Guay
    'DesertColossus#rocks#8801611424590464863': ['Adult|Region|Desert Colossus'],  # Colossus Small Rock Desert Entrance (adult)
    'DesertColossus#rocks#3151283906786313067': ['Child|Region|Desert Colossus'],  # Colossus Small Rock Desert Entrance (child)
    'DesertColossus#rocks#3996706393667627088': ['Adult|Region|Desert Colossus'],  # Colossus Small Rock Near Guays 1 (adult)
    'DesertColossus#rocks#17758323757509734186': ['Child|Region|Desert Colossus'],  # Colossus Small Rock Near Guays 1 (child)
    'DesertColossus#rocks#11645809275165132302': ['Adult|Region|Desert Colossus'],  # Colossus Small Rock Near Guays 2 (adult)
    'DesertColossus#rocks#9098182495644025696': ['Child|Region|Desert Colossus'],  # Colossus Small Rock Near Guays 2 (child)
    'DesertColossus#rocks#3891886645242384925': ['Adult|Region|Desert Colossus'],  # Colossus Small Rock Near Guays 3 (adult)
    'DesertColossus#rocks#1846829036121299313': ['Child|Region|Desert Colossus'],  # Colossus Small Rock Near Guays 3 (child)
    'DesertColossus#rocks#7189120978405291373': ['Adult|Region|Desert Colossus'],  # Colossus Small Rock Near Guays 4 (adult)
    'DesertColossus#rocks#3794108288976088388': ['Child|Region|Desert Colossus'],  # Colossus Small Rock Near Guays 4 (child)
    'DesertColossus#rocks#3421274023671655352': ['Adult|Region|Desert Colossus'],  # Colossus Small Rock Near Guays 5 (adult)
    'DesertColossus#rocks#18192086157806368451': ['Child|Region|Desert Colossus'],  # Colossus Small Rock Near Guays 5 (child)
    'DesertColossus#rocks#2257375462346864447': ['Adult|Region|Desert Colossus'],  # Colossus Small Rock Near Guays 6 (adult)
    'DesertColossus#rocks#17030155793043366699': ['Child|Region|Desert Colossus'],  # Colossus Small Rock Near Guays 6 (child)
    'DodongoCavern#pots#558580124832874594': ['Region|Dodongos Cavern Before Upper Lizalfos'],  # DC First Eye Switch Room Pot 1
    'DodongoCavern#pots#2530082567273905838': ['Region|Dodongos Cavern Before Upper Lizalfos'],  # DC First Eye Switch Room Pot 2
    'DodongoCavern#pots#4234933260265093025': ['Region|Dodongos Cavern Far Bridge'],  # DC Near Bomb Bag Pot 1
    'DodongoCavern#pots#7019968549718875208': ['Region|Dodongos Cavern Before Boss'],  # DC Near Boss Door Pot 1
    'DodongoCavern#pots#11604995372981625598': ['Region|Dodongos Cavern Before Boss'],  # DC Near Boss Door Pot 2
    'DodongoCavern#pots#1876671093443800633': ['Region|Dodongos Cavern Lower Right Side'],  # DC Near Lower Lizalfos Pot 1
    'DodongoCavern#pots#9774921074194675290': ['Region|Dodongos Cavern Lower Right Side'],  # DC Near Lower Lizalfos Pot 2
    'DodongoCavern#pots#12085163799643476292': ['Region|Dodongos Cavern Lower Right Side'],  # DC Outside Lower Lizalfos Pot 1
    'DodongoCavern#pots#6763794341906819086': ['Region|Dodongos Cavern Upper Lizalfos'],  # DC Upper Lizalfos Room Pot 1
    'FireTemple#gs#14706322686481615109': ['Fire Temple GS Boss Key Loop'],  # FiT GS Boss Key Loop
    'FireTemple#gs#12751796212121957464': ['Fire Temple GS Boulder Maze'],  # FiT GS Boulder Maze
    'FireTemple#gs#5556173334779815044': ['Fire Temple GS Scarecrow Climb'],  # FiT GS Scarecrow Climb
    'FireTemple#gs#9172014785497046138': ['Fire Temple GS Scarecrow Top'],  # FiT GS Scarecrow Top
    'FireTemple#gs#6789992996625105554': ['Fire Temple GS Song of Time Room'],  # FiT GS Song of Time Room
    'FireTemple#rocks#10887294463827394248': ['Region|Fire Temple Lower Locked Door', 'Souls|FiT Boss Key Loop Rock Breakable'],  # FiT Boss Key Loop GS Megaton Rock
    'FireTemple#pots#13720304619349543095': ['Region|Fire Temple Big Lava Room'],  # FiT Big Lava Room Pot 1
    'FireTemple#pots#12275059645282086381': ['Region|Fire Temple Big Lava Room'],  # FiT Big Lava Room Pot 2
    'FireTemple#pots#2839526458267949318': ['Region|Fire Temple Big Lava Room'],  # FiT Big Lava Room Pot 3
    'FireTemple#pots#15901054600830633268': ['Region|Fire Temple Narrow Path Room'],  # FiT East Central Room Pot 1
    'FireTemple#pots#14488990020963596026': ['Region|Fire Temple Narrow Path Room'],  # FiT East Central Room Pot 2
    'FireTemple#pots#12809751476932043688': ['Region|Fire Temple Flame Maze'],  # FiT Fire Maze Left Pot
    'FireTemple#pots#17781326666964833523': ['Region|Fire Temple Upper'],  # FiT Fire Maze Right Pot
    'FireTemple#pots#1614774357493893481': ['Region|Fire Temple Elevator Room'],  # FiT Fire Pillar Room Pot
    'ForestTemple#pots#14169869109292081997': ['Region|Forest Temple Block Push Room'],  # FoT Block Puzzle Room Pot 1
    'ForestTemple#pots#3947004986900705772': ['Region|Forest Temple Block Push Room'],  # FoT Block Puzzle Room Pot 2
    'ForestTemple#pots#5080915951880062416': ['Region|Forest Temple Block Push Room'],  # FoT Block Puzzle Room Pot 3
    'ForestTemple#pots#14344239269960841819': ['Region|Forest Temple Bow Region'],  # FoT Blue Poe Pot
    'ForestTemple#pots#9600596241209359414': ['Region|Forest Temple Central Area'],  # FoT Lobby Pot 1
    'ForestTemple#pots#12190827011300834192': ['Region|Forest Temple Central Area'],  # FoT Lobby Pot 2
    'ForestTemple#pots#6916546705775293667': ['Souls|FoT Well Chest Reach'],  # FoT Well Pot
    'GanonCastle#pots#13784984248963672668': ['Ganon'],  # Crumbling Castle Pot 1
    'GanonCastle#pots#15046736084248795685': ['Ganon'],  # Crumbling Castle Pot 2
    'GanonCastle#pots#7057323129962538362': ['Ganon'],  # Crumbling Castle Pot 3
    'GanonCastle#pots#1337254747199514230': ['Ganon'],  # Crumbling Castle Pot 4
    'GerudoFortress#gs#13037049463363052038': ['Adult|GF GS Archery Range'],  # Fortress GS Archery Range (adult)
    'GerudoFortress#gs#9362225887419425752': ['Adult|GF GS Top Floor'],  # Fortress GS Top Floor (adult)
    'GerudoFortress#pots#14149922038181651872': ['Adult|Region|Hideout 1 Torch Jail'],  # Fortress Jail 1 Pot (adult)
    'GerudoFortress#pots#12036531709858383178': ['Adult|Region|Hideout 2 Torches Jail'],  # Fortress Jail 2 Pot 1 (adult)
    'GerudoFortress#pots#6163979871466990965': ['Adult|Region|Hideout 2 Torches Jail'],  # Fortress Jail 2 Pot 2 (adult)
    'GerudoFortress#pots#14446042898084265136': ['Adult|Region|Hideout 3 Torches Jail'],  # Fortress Jail 3 Pot (adult)
    'GerudoFortress#pots#2601738864413660498': ['Adult|Region|Hideout 4 Torches Jail'],  # Fortress Jail 4 Pot (adult)
    'GerudoFortress#pots#18403153827746969167': ['Adult|Region|Hideout Kitchen Pots'],  # Fortress Kitchen Pot (adult)
    'GerudoFortress#pots#16326193461159913374': ['Adult|Hideout Break Room Pot 1'],  # Fortress War Room Pot (adult)
    'GerudoTrainingGround#4519534997122863169': ['Gerudo Training Ground Before Heavy Block Chest'],  # GTG Wolfos Room Chest
    'GerudoValley#pots#6896071498853277403': ['Adult|Region|GV Storms Grotto'],  # GV Storms Grotto Pot 1 (adult)
    'GerudoValley#pots#3407692112799570510': ['Adult|Region|GV Storms Grotto'],  # GV Storms Grotto Pot 2 (adult)
    'GerudoValley#pots#15334540056586068351': ['Adult|Region|GV Storms Grotto'],  # GV Storms Grotto Pot 3 (adult)
    'GerudoValley#pots#10851977283896645114': ['Adult|Region|GV Storms Grotto'],  # GV Storms Grotto Pot 4 (adult)
    'GerudoValley#rocks#4664881360046400269': ['Adult|Region|GV Fortress Side'],  # GV Small Rock Past Big Bridge (adult)
    'GerudoValley#rocks#161402875664343852': ['Adult|Region|Gerudo Valley'],  # GV Small Rock by Small Bridge 1 (adult)
    'GerudoValley#rocks#14087790011470090944': ['Child|Region|Gerudo Valley'],  # GV Small Rock by Small Bridge 1 (child)
    'GerudoValley#rocks#11999890871333516817': ['Adult|Region|Gerudo Valley'],  # GV Small Rock by Small Bridge 2 (adult)
    'GerudoValley#rocks#6693656883402690485': ['Child|Region|Gerudo Valley'],  # GV Small Rock by Small Bridge 2 (child)
    'GerudoValley#rocks#3887186300719322791': ['Adult|Region|Gerudo Valley'],  # GV Small Rock by Small Bridge 3 (adult)
    'GerudoValley#rocks#11208975108919442439': ['Child|Region|Gerudo Valley'],  # GV Small Rock by Small Bridge 3 (child)
    'GoronCity#pots#7233425345132106189': ['Child|Region|Goron City'],  # GC Bottom Stairway Pot (child)
    'GoronCity#pots#14670334697383013841': ['Adult|Region|Goron City'],  # GC Bottom Stairway Pot 1 (adult)
    'GoronCity#pots#16601055785856579612': ['Adult|Region|Goron City'],  # GC Bottom Stairway Pot 2 (adult)
    'GoronCity#pots#12642822393763357575': ['Adult|Region|Goron City'],  # GC West Stairway Pot 1 (adult)
    'GoronCity#pots#9364468317723295924': ['Child|Region|Goron City'],  # GC West Stairway Pot 1 (child)
    'GoronCity#pots#16213152929515968146': ['Adult|Region|Goron City'],  # GC West Stairway Pot 2 (adult)
    'GoronCity#pots#6278492438802004667': ['Child|Region|Goron City'],  # GC West Stairway Pot 2 (child)
    'GoronCity#rocks#12582170880756375404': ['Adult|Region|Goron City', 'Souls|GC Big Rocks Breakable'],  # GC Boulder Maze Small Rock (adult)
    'GoronCity#rocks#1632991845137831542': ['Child|Region|Goron City', 'Souls|GC Big Rocks Breakable'],  # GC Boulder Maze Small Rock (child)
    'Graveyard#free#3236392495739397075': ['Adult|Region|Graveyard Dampes Grave'],  # Dampe Race Rupee 1 (adult)
    'Graveyard#free#17177665557365847615': ['Adult|Region|Graveyard Dampes Grave'],  # Dampe Race Rupee 2 (adult)
    'Graveyard#free#1718356088455579946': ['Adult|Region|Graveyard Dampes Grave'],  # Dampe Race Rupee 3 (adult)
    'Graveyard#free#12976212884789503099': ['Adult|Region|Graveyard Dampes Grave'],  # Dampe Race Rupee 4 (adult)
    'Graveyard#free#2669035957658688527': ['Adult|Region|Graveyard Dampes Grave'],  # Dampe Race Rupee 5 (adult)
    'Graveyard#free#4184471392680640567': ['Adult|Region|Graveyard Dampes Grave'],  # Dampe Race Rupee 6 (adult)
    'Graveyard#free#8404733154085657768': ['Adult|Region|Graveyard Dampes Grave'],  # Dampe Race Rupee 7 (adult)
    'Graveyard#free#8987278980043647768': ['Adult|Region|Graveyard Dampes Grave'],  # Dampe Race Rupee 8 (adult)
    'Graveyard#rocks#7220582405369522243': ['Adult|Region|Graveyard'],  # Graveyard Small Rock By Entrance (adult)
    'Graveyard#rocks#8769999659774163216': ['Child|Region|Graveyard'],  # Graveyard Small Rock By Entrance (child)
    'HountedWasteland#crates#12727181966767362695': ['Adult|Wasteland Crate Near Colossus'],  # Wasteland Crate (adult)
    'HountedWasteland#crates#17072091790119450948': ['Souls|Wasteland Child Crate'],  # Wasteland Crate (child)
    'HyruleCastle#pots#10059814395578920693': ['Region|Hyrule Castle Grounds'],  # HC Front Gate Pot 1
    'HyruleCastle#pots#3850073398103270554': ['Region|Hyrule Castle Grounds'],  # HC Front Gate Pot 2
    'HyruleCastle#pots#17403667611047276834': ['Region|Hyrule Castle Grounds'],  # HC Near Ladder Pot 3
    'HyruleCastle#pots#14678650210325974267': ['Region|Hyrule Castle Grounds'],  # HC Near Ladder Pot 4
    'HyruleCastle#trees#14682910199250480023': ['Region|Hyrule Castle Grounds', 'Souls|HC Trees Rollable'],  # HC Hedges Tree
    'HyruleCastle#trees#6668469451194880309': ['Region|Hyrule Castle Grounds', 'Souls|HC Trees Rollable'],  # HC Storms Grotto Tree
    'HyruleField#pots#12433346503492556092': ['Adult|HF Cow Grotto Pot 1'],  # HF Near GV Rock Grotto Pot 1 (adult)
    'HyruleField#pots#1439274781043171114': ['Child|HF Cow Grotto Pot 1'],  # HF Near GV Rock Grotto Pot 1 (child)
    'HyruleField#pots#17838365680427384562': ['Adult|HF Cow Grotto Pot 1'],  # HF Near GV Rock Grotto Pot 2 (adult)
    'HyruleField#pots#8132480728943356272': ['Child|HF Cow Grotto Pot 1'],  # HF Near GV Rock Grotto Pot 2 (child)
    'HyruleField#pots#16400245230574378269': ['Child|Region|Lake Hylia'],  # LH South Bank Pot 1 (child)
    'HyruleField#pots#8977808724731648233': ['Child|Region|Lake Hylia'],  # LH South Bank Pot 2 (child)
    'HyruleField#pots#7629603093975129142': ['Souls|HF Ranch Grotto Pots'],  # LLR Grotto Pot 1 (child)
    'HyruleField#pots#3747825875636115828': ['Souls|HF Ranch Grotto Pots'],  # LLR Grotto Pot 2 (child)
    'HyruleField#pots#5236682125833187881': ['Souls|HF Ranch Grotto Pots'],  # LLR Grotto Pot 3 (child)
    'HyruleField#pots#1003681645323701836': ['Souls|HF Ranch Grotto Pots'],  # LLR Grotto Pot 4 (child)
    'HyruleField#rocks#8040993757853149095': ['Child|Region|Hyrule Field'],  # HF KaK Entrance Small Rock 1 (child)
    'HyruleField#rocks#16403770190582583828': ['Child|Region|Hyrule Field'],  # HF KaK Entrance Small Rock 2 (child)
    'HyruleField#rocks#18118085020877564799': ['Child|Region|Hyrule Field'],  # HF KaK Entrance Small Rock 3 (child)
    'HyruleField#rocks#17622124669395045653': ['Adult|Region|Hyrule Field'],  # HF Small Rock South Of GV 1 (adult)
    'HyruleField#rocks#8033380555144713456': ['Child|Region|Hyrule Field'],  # HF Small Rock South Of GV 1 (child)
    'HyruleField#rocks#9075422221887327651': ['Adult|Region|Hyrule Field'],  # HF Small Rock South Of GV 2 (adult)
    'HyruleField#rocks#14633400672259963744': ['Child|Region|Hyrule Field'],  # HF Small Rock South Of GV 2 (child)
    'HyruleField#rocks#9149464054892125753': ['Adult|Region|Hyrule Field'],  # HF Small Rock South Of GV 3 (adult)
    'HyruleField#rocks#220530141870229252': ['Child|Region|Hyrule Field'],  # HF Small Rock South Of GV 3 (child)
    'HyruleField#rocks#12830501860874391361': ['Adult|Region|Hyrule Field'],  # HF Small Rock by Grotto Near GV 1 (adult)
    'HyruleField#rocks#3817329614376327303': ['Child|Region|Hyrule Field'],  # HF Small Rock by Grotto Near GV 1 (child)
    'HyruleField#rocks#321976280272956796': ['Adult|Region|Hyrule Field'],  # HF Small Rock by Grotto Near GV 2 (adult)
    'HyruleField#rocks#11775162899811054217': ['Child|Region|Hyrule Field'],  # HF Small Rock by Grotto Near GV 2 (child)
    'HyruleField#rocks#10495799149339563142': ['Adult|Region|Hyrule Field'],  # HF Small Rock by Grotto Near GV 3 (adult)
    'HyruleField#rocks#6105291056585907279': ['Child|Region|Hyrule Field'],  # HF Small Rock by Grotto Near GV 3 (child)
    'HyruleField#rocks#5615843072514010626': ['Adult|Region|Hyrule Field'],  # HF Small Rock by Grotto Near GV 4 (adult)
    'HyruleField#rocks#16645699538870768077': ['Child|Region|Hyrule Field'],  # HF Small Rock by Grotto Near GV 4 (child)
    'HyruleField#trees#7910060671215256572': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Beside LLR 1 (adult)
    'HyruleField#trees#17772713014165831816': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Beside LLR 1 (child)
    'HyruleField#trees#4218584745687975386': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Beside LLR 2 (adult)
    'HyruleField#trees#14746004663600537193': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Beside LLR 2 (child)
    'HyruleField#trees#6065203273564369222': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near East Bomb Grotto 1 (adult)
    'HyruleField#trees#12827680079997267992': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near East Bomb Grotto 1 (child)
    'HyruleField#trees#12137861042058028060': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near East Bomb Grotto 2 (adult)
    'HyruleField#trees#12901759018495139016': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near East Bomb Grotto 2 (child)
    'HyruleField#trees#4202610557562597895': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near East Bomb Grotto 3 (adult)
    'HyruleField#trees#14949060154181808701': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near East Bomb Grotto 3 (child)
    'HyruleField#trees#13370813738128397064': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near East Bomb Grotto 4 (adult)
    'HyruleField#trees#4854833651331764551': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near East Bomb Grotto 4 (child)
    'HyruleField#trees#7474322845678586878': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near LLR Entrance 1 (adult)
    'HyruleField#trees#11360839127659481687': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near LLR Entrance 1 (child)
    'HyruleField#trees#5458351023770449749': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near LLR Entrance 2 (adult)
    'HyruleField#trees#11911719197298195722': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near LLR Entrance 2 (child)
    'HyruleField#trees#5614088541996338867': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near LLR Entrance 3 (adult)
    'HyruleField#trees#10879618382927558545': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near LLR Entrance 3 (child)
    'HyruleField#trees#6223660235487685854': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near LLR Entrance 4 (adult)
    'HyruleField#trees#13290121916491266930': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near LLR Entrance 4 (child)
    'HyruleField#trees#9436671947768854950': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near NW Storm Grotto 1 (adult)
    'HyruleField#trees#13625730132309156416': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near NW Storm Grotto 2 (adult)
    'HyruleField#trees#6329660253565517319': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near NW Storm Grotto 2 (child)
    'HyruleField#trees#7635614797851048491': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near NW Storm Grotto 2 (child)
    'HyruleField#trees#7401731690452636829': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near Path to LLR (adult)
    'HyruleField#trees#9244209797274743608': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Near Path to LLR (child)
    'HyruleField#trees#8872817083316962397': ['Adult|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Ruins Near Market (adult)
    'HyruleField#trees#9860797772243961676': ['Child|Region|Hyrule Field', 'Souls|HF Trees Rollable'],  # HF Tree Ruins Near Market (child)
    'HyruleField#trees#3033051943232834543': ['Adult|Region|Lake Hylia', 'Souls|LH Trees Rollable'],  # LH Tree by HF Entrance 1 (adult)
    'HyruleField#trees#2057863984925335673': ['Child|Region|Lake Hylia', 'Souls|LH Trees Rollable'],  # LH Tree by HF Entrance 1 (child)
    'HyruleField#trees#6634328619385342310': ['Child|Region|Lake Hylia', 'Souls|LH Trees Rollable'],  # LH Tree by HF Entrance 1 (child)
    'HyruleField#trees#7165623237974597787': ['Adult|Region|Lake Hylia', 'Souls|LH Trees Rollable'],  # LH Tree by HF Entrance 2 (adult)
    'HyruleField#trees#2274960724750589737': ['Adult|Region|Lake Hylia', 'Souls|LH Trees Rollable'],  # LH Tree on South Bank 1 (adult)
    'HyruleField#trees#8498469865312032287': ['Child|Region|Lake Hylia', 'Souls|LH Trees Rollable'],  # LH Tree on South Bank 1 (child)
    'HyruleField#trees#3818811429225407652': ['Adult|Region|Lake Hylia', 'Souls|LH Trees Rollable'],  # LH Tree on South Bank 2 (adult)
    'HyruleField#trees#3738284544038345833': ['Child|Region|Lake Hylia', 'Souls|LH Trees Rollable'],  # LH Tree on South Bank 2 (child)
    'HyruleField#trees#7072875581016876419': ['Adult|Region|Lake Hylia', 'Souls|LH Trees Rollable'],  # LH Tree on South Bank 3 (adult)
    'HyruleField#trees#944053536421371717': ['Child|Region|Lake Hylia', 'Souls|LH Trees Rollable'],  # LH Tree on South Bank 3 (child)
    'IceCavern#gs#14822647495538506998': ['Ice Cavern GS Push Block Room'],  # IC GS Block Puzzle
    'IceCavern#gs#1612219105489330028': ['Ice Cavern GS Heart Piece Room'],  # IC GS East Room
    'IceCavern#gs#7165255787572043804': ['Ice Cavern GS Spinning Scythe Room'],  # IC GS Spinning Blade
    'IceCavern#pots#9643663083142689369': ['Region|Ice Cavern Map Room'],  # IC Back Room Pot 1
    'IceCavern#pots#3105481948394149361': ['Region|Ice Cavern Map Room'],  # IC Back Room Pot 2
    'IceCavern#pots#17314383705983097019': ['Region|Ice Cavern Behind Ice Walls'],  # IC East Room Pot 1
    'IceCavern#pots#15011057361189787608': ['Region|Ice Cavern Behind Ice Walls'],  # IC East Room Pot 2
    'IceCavern#pots#15712947819189423505': ['Region|Ice Cavern Spinning Blades'],  # IC First Room Pot 1
    'IceCavern#pots#1432738477026131973': ['Region|Ice Cavern Spinning Blades'],  # IC Second Hallway Pot 1
    'IceCavern#pots#1222751158157747144': ['Region|Ice Cavern Spinning Blades'],  # IC Second Hallway Pot 2
    'InsideGanonCastle#pots#5049143857891510188': ['Region|Ganons Castle Light Trial Boulder Room'],  # Ganon's Castle Light Boulder Room Pot
    'InsideGanonCastle#pots#12580230096078651207': ['Region|Ganons Castle Light Trial Ending'],  # Ganon's Castle Light Fake Wall Pot
    'InsideGanonCastle#pots#3176226373531822041': ['Region|Ganons Castle Shadow Trial Second Gap'],  # Ganon's Castle Shadow Pot 1
    'InsideGanonCastle#pots#11807736569286227819': ['Region|Ganons Castle Shadow Trial Second Gap'],  # Ganon's Castle Shadow Pot 2
    'InsideGanonCastle#pots#1281722240804523266': ['Region|Ganons Castle Shadow Trial Second Gap'],  # Ganon's Castle Shadow Pot 3
    'InsideGanonCastle#pots#9187095075410950305': ['Region|Ganons Castle Water Trial Ending'],  # Ganon's Castle Water Pot
    'InsideJabuJabuBelly#gs#13852835165271311030': ['Jabu Jabus Belly GS Lobby Basement Lower'],  # Jabu GS Lobby Basement Lower
    'InsideJabuJabuBelly#gs#11283202900158580106': ['Jabu Jabus Belly GS Lobby Basement Upper'],  # Jabu GS Lobby Basement Upper
    'InsideJabuJabuBelly#gs#15983944335296207002': ['Jabu Jabus Belly GS Near Boss'],  # Jabu GS Near Boss
    'InsideJabuJabuBelly#gs#11513774157335944149': ['Jabu Jabus Belly GS Water Switch Room'],  # Jabu GS Water Switch
    'InsideJabuJabuBelly#pots#6978589088482176618': ['Region|Jabu Jabus Belly Past Big Octo'],  # Jabu After Big Octo Pot 1
    'InsideJabuJabuBelly#pots#11286310503376671564': ['Region|Jabu Jabus Belly Main'],  # Jabu B1 Southeast Room Pot 1
    'InsideJabuJabuBelly#pots#9356640604710933239': ['Region|Jabu Jabus Belly Main'],  # Jabu Water Switch Room Pot 1
    'InsideJabuJabuBelly#pots#17008314122241535243': ['Region|Barinade Boss Room'],  # Jabu Boss Room Pot 1
    'InsideJabuJabuBelly#pots#7236701055993128778': ['Region|Barinade Boss Room'],  # Jabu Boss Room Pot 2
    'InsideJabuJabuBelly#pots#13226303525664955816': ['Region|Barinade Boss Room'],  # Jabu Boss Room Pot 3
    'InsideJabuJabuBelly#pots#4451366174329825617': ['Region|Barinade Boss Room'],  # Jabu Boss Room Pot 4
    'InsideJabuJabuBelly#pots#5637390904733861408': ['Region|Barinade Boss Room'],  # Jabu Boss Room Pot 5
    'InsideJabuJabuBelly#pots#8321479553829035058': ['Region|Barinade Boss Room'],  # Jabu Boss Room Pot 6
    'KakarikoVillage#pots#7213843677856822468': ['Adult|Region|Kakariko Village'],  # KaK Gate to DMT Tower Pot (adult)
    'KakarikoVillage#pots#8015913209367877534': ['Child|Region|Kakariko Village'],  # KaK Gate to DMT Tower Pot (child)
    'KakarikoVillage#pots#14020355262484604054': ['Adult|Region|Kak Impas House'],  # KaK Impas House Pot 1 (adult)
    'KakarikoVillage#pots#2664667477796335039': ['Adult|Region|Kak Impas House'],  # KaK Impas House Pot 2 (adult)
    'KakarikoVillage#pots#10132571390884605046': ['Adult|Region|Kak Impas House'],  # KaK Impas House Pot 4 (adult)
    'KakarikoVillage#pots#700577879275312973': ['Child|Region|Kak Impas House'],  # Kak Impas House Pot 1 (child)
    'KakarikoVillage#pots#3252807497395580785': ['Child|Region|Kak Impas House'],  # Kak Impas House Pot 2 (child)
    'KakarikoVillage#pots#17417703929745359430': ['Adult|Region|Kak Impas House'],  # Kak Impas House Pot 3 (adult)
    'KakarikoVillage#pots#18078110404684471865': ['Child|Region|Kak Impas House'],  # Kak Impas House Pot 3 (child)
    'KakarikoVillage#pots#14122332566338914320': ['Child|Region|Kak Impas House'],  # Kak Impas House Pot 4 (child)
    'KakarikoVillage#pots#17332353328325691959': ['Adult|Region|Kakariko Village'],  # Kak Outside Impas House Pot (adult)
    'KakarikoVillage#pots#17991454493447452409': ['Child|Region|Kakariko Village'],  # Kak Outside Impas House Pot (child)
    'KakarikoVillage#pots#6663933541925368008': ['Adult|Region|Kak Backyard'],  # KaK Outside Granny's Cauldron Pot 1 (adult)
    'KakarikoVillage#pots#14889198299869016305': ['Adult|Region|Kak Backyard'],  # KaK Outside Granny's Cauldron Pot 2 (adult)
    'KakarikoVillage#pots#10165937155993394562': ['Child|Region|Kak Backyard'],  # KaK Outside Grannys Cauldron Pot 1 (child)
    'KakarikoVillage#pots#35339038829944767': ['Child|Region|Kak Backyard'],  # KaK Outside Grannys Cauldron Pot 2 (child)
    'KakarikoVillage#trees#16206101463308204390': ['Adult|Region|Kakariko Village', 'Souls|Kak Trees Rollable'],  # Kak Central Village Tree (adult)
    'KokiriForest#trees#6773253737981046726': ['Adult|Region|Kokiri Forest', 'Souls|KF Trees Rollable'],  # KF Tree Near HF Entrance 1 (adult)
    'KokiriForest#trees#8081385000376875395': ['Child|Region|Kokiri Forest', 'Souls|KF Trees Rollable'],  # KF Tree Near HF Entrance 1 (child)
    'KokiriForest#trees#16679436462789486217': ['Adult|Region|Kokiri Forest', 'Souls|KF Trees Rollable'],  # KF Tree Near HF Entrance 2 (adult)
    'KokiriForest#trees#13406223599913557': ['Child|Region|Kokiri Forest', 'Souls|KF Trees Rollable'],  # KF Tree Near HF Entrance 2 (child)
    'KokiriForest#trees#16289857062629223401': ['Adult|Region|Kokiri Forest', 'Souls|KF Trees Rollable'],  # KF Tree Near LW Entrance (adult)
    'KokiriForest#trees#960339589683708397': ['Child|Region|Kokiri Forest', 'Souls|KF Trees Rollable'],  # KF Tree Near LW Entrance (child)
    'KokiriForest#trees#8791123278103287700': ['Adult|Region|Kokiri Forest', 'Souls|KF Trees Rollable'],  # KF Tree Near Training Grounds (adult)
    'KokiriForest#trees#1776403076916983857': ['Child|Region|Kokiri Forest', 'Souls|KF Trees Rollable'],  # KF Tree Near Training Grounds (child)
    'Market#pots#10790097866069291961': ['Child|Region|Market Back Alley'],  # Market Alley Near Blue Door Pot (child)
    'Market#pots#13625579619088899452': ['Child|Region|Market Back Alley'],  # Market Alley Near Richard's House Pot 1 (child)
    'Market#pots#7026635600153347152': ['Child|Region|Market Back Alley'],  # Market Alley Near Richard's House Pot 2 (child)
    'Market#pots#1023031635146699070': ['Child|Region|Market'],  # Market Balcony Pot 1 (child)
    'Market#pots#17535587547850276606': ['Child|Region|Market'],  # Market Balcony Pot 2 (child)
    'Market#pots#12290558272066687065': ['Child|Region|Market'],  # Market Balcony Pot 3 (child)
    'Market#pots#15640208633097747924': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 01 (child)
    'Market#pots#7250344944862033169': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 02 (child)
    'Market#pots#13975641145686964401': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 03 (child)
    'Market#pots#5831980957101408041': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 04 (child)
    'Market#pots#3102293137454811300': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 05 (child)
    'Market#pots#15903102006731147891': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 06 (child)
    'Market#pots#4262167623178799478': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 07 (child)
    'Market#pots#14307285627541295517': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 08 (child)
    'Market#pots#2026157113981043805': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 09 (child)
    'Market#pots#6305438045388642560': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 10 (child)
    'Market#pots#13550170368761162591': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 11 (child)
    'Market#pots#4541346301504764442': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 12 (child)
    'Market#pots#4349592517917306866': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 13 (child)
    'Market#pots#17261237591139782514': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 14 (child)
    'Market#pots#9161085961847838380': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 15 (child)
    'Market#pots#355724575355865248': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 16 (child)
    'Market#pots#9431172931320301236': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 17 (child)
    'Market#pots#17337660928398648347': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 18 (child)
    'Market#pots#12582583935041109669': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 19 (child)
    'Market#pots#7228035372353946866': ['Child|Region|Market Guard House'],  # Market Guard House Child Pot 20 (child)
    'Market#pots#1661231129625843374': ['Adult|Region|Market Guard House'],  # Poe Hut Pot 21 (adult)
    'Market#pots#7521824399864207059': ['Adult|Region|Market Guard House'],  # Poe Hut Pot 28 (adult)
    'Market#trees#15208331741259317796': ['Child|Region|Market', 'Souls|Market Trees Rollable'],  # Market Tree Main Square (child)
    'ShadowTemple#pots#14017012371096777227': ['Region|Shadow Temple Beginning'],  # Shadow After Torches Room Pot
    'ShadowTemple#pots#6776181446576910895': ['Region|Shadow Temple Beginning'],  # Shadow Map Chest Pot
    'ShadowTemple#pots#17689953228344661448': ['Region|Shadow Temple Beginning'],  # Shadow Torches Room Pot 1
    'ShadowTemple#pots#5137262787253127252': ['Region|Shadow Temple Beginning'],  # Shadow Torches Room Pot 2
    'ShadowTemple#pots#637997711414805291': ['Region|Shadow Temple Beginning'],  # Shadow Whispering Walls Pot 1
    'ShadowTemple#pots#10043160893858466207': ['Region|Shadow Temple Beginning'],  # Shadow Whispering Walls Pot 2
    'ShadowTemple#pots#6866982547773490759': ['Region|Shadow Temple Beginning'],  # Shadow Whispering Walls Pot 3
    'ShadowTemple#pots#10356635971059791941': ['Region|Shadow Temple Beginning'],  # Shadow Whispering Walls Pot 4
    'ShadowTemple#pots#17854956688468606247': ['Region|Shadow Temple Beginning'],  # Shadow Whispering Walls Pot 5
    'ShadowTemple#pots#5186468140174045596': ['Region|Shadow Temple After Wind'],  # Shadow After Wind Room Pot
    'ShadowTemple#pots#9863928399380026377': ['Region|Shadow Temple Wind Tunnel'],  # Shadow Wind Tunnel Pot 1
    'ShadowTemple#pots#15429078377557359609': ['Region|Shadow Temple Wind Tunnel'],  # Shadow Wind Tunnel Pot 2
    'ShadowTemple#pots#11474152021729303804': ['Region|Shadow Temple Huge Pit'],  # Shadow B3 Large Room Pot
    'ShadowTemple#pots#10246279987220488515': ['Region|Shadow Temple Huge Pit'],  # Shadow Falling Spikes Pot 2
    'ShadowTemple#pots#599553213768790720': ['Region|Shadow Temple Huge Pit'],  # Shadow Falling Spikes Pot 3
    'ShadowTemple#pots#942717339458442898': ['Region|Shadow Temple Huge Pit'],  # Shadow Invisible Blades Pot 1
    'ShadowTemple#pots#10054939734302812185': ['Region|Shadow Temple Huge Pit'],  # Shadow Invisible Blades Pot 2
    'ShadowTemple#pots#6352163088611595134': ['Region|Shadow Temple Huge Pit'],  # Shadow Invisible Blades Pot 3
    'ShadowTemple#pots#2739008401552783208': ['Region|Shadow Temple Huge Pit'],  # Shadow Invisible Blades Pot 4
    'ShadowTemple#pots#15785610174252975907': ['Souls|Shadow Falling Spikes Chest 1 Reach'],  # Shadow Falling Spikes Pot 1
    'ShadowTemple#pots#11721675795691289040': ['Region|Shadow Temple Boat'],  # Shadow Ferry Room Dock Pot 1
    'ShadowTemple#pots#15975907892717926899': ['Region|Shadow Temple Boat'],  # Shadow Ferry Room Dock Pot 2
    'ShadowTemple#pots#17044246235202554271': ['Souls|Shadow Boat Scarecrow Reach'],  # Shadow Ferry Room 1st Scarecrow Pot 1
    'ShadowTemple#pots#3535930098895909483': ['Region|Shadow Temple Beyond Boat Scarecrow'],  # Shadow Ferry Room 2nd Scarecrow Pot 1
    'ShadowTemple#pots#645964684709624210': ['Region|Shadow Temple Beyond Boat Scarecrow'],  # Shadow Ferry Room 2nd Scarecrow Pot 2
    'ShadowTemple#pots#8781054380795091131': ['Region|Shadow Temple Beyond Boat Scarecrow'],  # Shadow Ferry Room 2nd Scarecrow Pot 3
    'ShadowTemple#pots#9913774638860555567': ['Region|Shadow Temple Before Boss'],  # Shadow Ferry Room Falling Pillar Pot
    'SpiritTemple#gs#12959656942046734931': ['Spirit Temple GS Lobby'],  # SpT GS Big Statue Right Side
    'SpiritTemple#gs#5086449036385341804': ['Souls|SpT GS Big Statue Scarecrow Reach'],  # SpT GS Big Statue Scarecrow
    'SpiritTemple#pots#2307858130780472122': ['Region|Spirit Temple Beyond Anubis Room'],  # SpT Armos Switch Room Pot 1
    'SpiritTemple#pots#679707632344397059': ['Region|Spirit Temple Beyond Anubis Room'],  # SpT Armos Switch Room Pot 2
    'SpiritTemple#pots#13333368700054583083': ['Region|Child Spirit Temple', 'Souls|SpT Child Bridge Chest Reach'],  # SpT Before Child Climb Pot
    'SpiritTemple#pots#10768155177622331490': ['Region|Child Spirit Temple', 'Souls|SpT Child Bridge Chest Reach'],  # SpT Child Anubis Pot 1
    'SpiritTemple#pots#5889917625901158911': ['Region|Child Spirit Temple', 'Souls|SpT Child Bridge Chest Reach'],  # SpT Child Anubis Pot 2
    'SpiritTemple#pots#17832064472493387916': ['Region|Child Spirit Temple', 'Souls|SpT Child Bridge Chest Reach'],  # SpT Child Anubis Pot 3
    'SpiritTemple#pots#7951190351490769890': ['Spirit Temple Central Chamber Flying Pot 1'],  # SpT Big Statue Room Pot 1
    'SpiritTemple#pots#11376619372284527696': ['Spirit Temple Central Chamber Flying Pot 1'],  # SpT Big Statue Room Pot 2
    'SpiritTemple#pots#103563951645462556': ['Region|Spirit Temple Lobby'],  # SpT Lobby Left Pot 1
    'SpiritTemple#pots#17137051788597509779': ['Region|Spirit Temple Lobby'],  # SpT Lobby Left Pot 1
    'SpiritTemple#pots#14639467075158265290': ['Region|Spirit Temple Lobby'],  # SpT Lobby Left Pot 2
    'SpiritTemple#pots#3892291898975768871': ['Region|Spirit Temple Lobby'],  # SpT Lobby Left Pot 2
    'SpiritTemple#pots#16244368682301461195': ['Region|Spirit Temple Lobby'],  # SpT Lobby Right Pot 1
    'SpiritTemple#pots#5871571106450718234': ['Region|Spirit Temple Lobby'],  # SpT Lobby Right Pot 1
    'SpiritTemple#pots#3030155917724115111': ['Region|Spirit Temple Lobby'],  # SpT Lobby Right Pot 2
    'SpiritTemple#pots#9856880919248647941': ['Region|Spirit Temple Lobby'],  # SpT Lobby Right Pot 2
    'SpiritTemple#pots#5898541057490100836': ['Region|Spirit Temple Big Mirror Room'],  # SpT Moving Wall Pot 1
    'SpiritTemple#pots#12710212233257432556': ['Region|Spirit Temple Big Mirror Room'],  # SpT Moving Wall Pot 2
    'WaterTemple#gs#4399424945134189769': ['Souls|WT East Cracked Room Open', 'Souls|WT Hookshot at Low Water'],  # WT GS East Cracked Wall
    'WaterTemple#gs#16157272130665282352': ['Water Temple GS Central Pillar', 'Water Temple Central Pillar Chest'],  # WT GS Lower Central Pillar
    'WaterTemple#11682974908842171598': ['Water Temple Central Pillar Chest'],  # WT Lower Central Pillar Chest
    'WaterTemple#pots#1279554567131519582': ['Region|Water Temple Cracked Wall'],  # WT 2F Lobby Cracked Wall Pot 1
    'WaterTemple#pots#4025608826386451139': ['Region|Water Temple Cracked Wall'],  # WT 2F Lobby Cracked Wall Pot 2
    'WaterTemple#pots#4630615646721664618': ['Water Temple Compass Chest'],  # WT Compass Chest Pot
    'WaterTemple#pots#6304980196399281219': ['Region|Water Temple River'],  # WT River Pot
    'ZoraDomain#pots#502205486743214712': ['Child|Region|Zoras Domain'],  # ZD Near Diving Mini Game Pot 2 (child)
    'ZoraDomain#pots#3017923073533463600': ['Child|Region|Zoras Domain'],  # ZD Near Diving Mini Game Pot 3 (child)
    'ZoraDomain#pots#17898665685256629105': ['Adult|Region|Zoras Domain'],  # ZD Near King Zora Pot 1 (adult)
    'ZoraDomain#pots#18012220795750713118': ['Child|Region|Zoras Domain'],  # ZD Near King Zora Pot 1 (child)
    'ZoraDomain#pots#11485316373740385896': ['Adult|Region|Zoras Domain'],  # ZD Near King Zora Pot 2 (adult)
    'ZoraDomain#pots#9958385985924819249': ['Adult|Region|Zoras Domain'],  # ZD Near King Zora Pot 3 (adult)
    'ZoraDomain#pots#7194907290487948071': ['Adult|Region|Zoras Domain'],  # ZD Near Shop Pot (adult)
    'ZoraDomain#pots#8376134792258235941': ['Child|Region|Zoras Domain'],  # ZD Near Shop Pot (child)
    'ZoraFountain#pots#12389449717548603491': ['Adult|Region|ZF Hidden Cave'],  # ZF Hidden Cave Pot (adult)
    'ZoraFountain#pots#10835121848480419248': ['Child|Region|Zoras Fountain'],  # ZF Outside Jabu Pot 1 (child)
    'ZoraFountain#pots#11382955502959013110': ['Child|Region|Zoras Fountain'],  # ZF Outside Jabu Pot 2 (child)
    'ZoraFountain#pots#7692213673625838330': ['Child|Region|Zoras Fountain'],  # ZF Outside Jabu Pot 3 (child)
    'ZoraFountain#pots#697465442349235192': ['Child|Region|Zoras Fountain'],  # ZF Outside Jabu Pot 4 (child)
    'ZoraRiver#free#11455676800795329345': ['ZR Near Open Grotto Freestanding PoH'],  # ZR Near Domain PoH
    'ZoraRiver#free#4189391771527808272': ['ZR Near Domain Freestanding PoH'],  # ZR Near Raised Grottos PoH
    'ZoraRiver#free#3661284024861567877': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 01
    'ZoraRiver#free#12818104578529512147': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 02
    'ZoraRiver#free#13410543774724933525': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 03
    'ZoraRiver#free#9871945473853767030': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 04
    'ZoraRiver#free#17324353931517538893': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 05
    'ZoraRiver#free#11633715633323756970': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 06
    'ZoraRiver#free#3922348358728399997': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 07
    'ZoraRiver#free#1391937830947703725': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 08
    'ZoraRiver#free#4690834361593581821': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 09
    'ZoraRiver#free#1308828964686406569': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 10
    'ZoraRiver#free#18049114647202169539': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 11
    'ZoraRiver#free#5230435736251084516': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 12
    'ZoraRiver#free#9119591811446675392': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 13
    'ZoraRiver#free#1482691670641189285': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 14
    'ZoraRiver#free#9631182645511745726': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 15
    'ZoraRiver#free#4582064739131737845': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 16
    'ZoraRiver#free#3328888660444152381': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 17
    'ZoraRiver#free#2298283628328435720': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 18
    'ZoraRiver#free#15482102146451554097': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 19
    'ZoraRiver#free#6048109687318133293': ['Souls|ZR River Rupees Reach'],  # ZR Rupee 20
    'ZoraRiver#pots#10869334366827386783': ['Adult|Region|ZR Storms Grotto'],  # ZR Storms Grotto Pot 1 (adult)
    'ZoraRiver#pots#5730330007630899881': ['Child|Region|ZR Storms Grotto'],  # ZR Storms Grotto Pot 1 (child)
    'ZoraRiver#pots#4776081376285256939': ['Adult|Region|ZR Storms Grotto'],  # ZR Storms Grotto Pot 2 (adult)
    'ZoraRiver#pots#8980910965654538945': ['Child|Region|ZR Storms Grotto'],  # ZR Storms Grotto Pot 2 (child)
    'ZoraRiver#pots#8953658065056150046': ['Adult|Region|ZR Storms Grotto'],  # ZR Storms Grotto Pot 3 (adult)
    'ZoraRiver#pots#5095784848033030406': ['Child|Region|ZR Storms Grotto'],  # ZR Storms Grotto Pot 3 (child)
    'ZoraRiver#rocks#17019758987192094710': ['Adult|Region|Zora River'],  # ZR Small Rock Behind Beans Man (adult)
    'ZoraRiver#rocks#17949292987925547918': ['Child|Region|Zora River'],  # ZR Small Rock Behind Beans Man (child)
    'ZoraRiver#rocks#15818815631206221451': ['Adult|Region|Zora River'],  # ZR Small Rock Outside Storm Grotto 1 (adult)
    'ZoraRiver#rocks#2663263298906525797': ['Child|Region|Zora River'],  # ZR Small Rock Outside Storm Grotto 1 (child)
    'ZoraRiver#rocks#13737853645147528759': ['Adult|Region|Zora River'],  # ZR Small Rock Outside Storm Grotto 2 (adult)
    'ZoraRiver#rocks#5153283257875856350': ['Child|Region|Zora River'],  # ZR Small Rock Outside Storm Grotto 2 (child)
    'ZoraRiver#rocks#12357333631332004666': ['Adult|Region|Zora River'],  # ZR Small Rock Outside Storm Grotto 3 (adult)
    'ZoraRiver#rocks#6005721242265519567': ['Child|Region|Zora River'],  # ZR Small Rock Outside Storm Grotto 3 (child)
    'ZoraRiver#rocks#2371172516158343997': ['Adult|Region|Zora River'],  # ZR Small Rock Outside Storm Grotto 4 (adult)
    'ZoraRiver#rocks#14826555421246983691': ['Child|Region|Zora River'],  # ZR Small Rock Outside Storm Grotto 4 (child)
    'ZoraRiver#rocks#4826518667068841696': ['Adult|Region|Zora River'],  # ZR Small Rock by Fairy Grotto 1 (adult)
    'ZoraRiver#rocks#13320994476481854351': ['Child|Region|Zora River'],  # ZR Small Rock by Fairy Grotto 1 (child)
    'ZoraRiver#rocks#2027803741890732419': ['Adult|Region|Zora River'],  # ZR Small Rock by Fairy Grotto 2 (adult)
    'ZoraRiver#rocks#16270014503275548770': ['Child|Region|Zora River'],  # ZR Small Rock by Fairy Grotto 2 (child)
    'ZoraRiver#rocks#17344143844704392683': ['Adult|Region|Zora River'],  # ZR Small Rock by Fairy Grotto 3 (adult)
    'ZoraRiver#rocks#2204724976020882097': ['Child|Region|Zora River'],  # ZR Small Rock by Fairy Grotto 3 (child)
    'ZoraRiver#rocks#17845102228874376901': ['Adult|Region|Zora River'],  # ZR Small Rock by Fairy Grotto 4 (adult)
    'ZoraRiver#rocks#2222529920688210414': ['Child|Region|Zora River'],  # ZR Small Rock by Fairy Grotto 4 (child)
    'npc#Kak Man on Roof': ['Kak Man on Roof'],  # Kak Man on Roof
    'npc#LH Lab Dive': ['LH Lab Dive'],  # LH Lab Dive
})
# What the Gold Skulltulas ask for in the remake (1 Jan 2027). Without grounds of this kind a place keeps the rule it had.
out['location_rules'].update({
    # seen in the game (28 Dec 2026), three guides of the remake agree
    "Dodongos Cavern GS Side Room Near Lower Lizalfos": "can_blast_or_smash",
    "Dodongos Cavern GS Vines Above Stairs": "at('Dodongos Cavern Climb', True) and (can_use(Slingshot) or can_use(Boomerang) or can_use(Bow) or can_use(Hookshot))",
    "Dodongos Cavern GS Alcove Above Stairs": "can_adult_attack or can_child_attack",
    # at least two guides of the remake agree
    "Graveyard GS Wall": "(can_use(Boomerang) or can_use(Hookshot)) and at_night",
    "Wasteland GS": "can_adult_attack or can_child_attack",  # 1.2 m up, no gap in front
    "Deku Tree GS Basement Back Room": "can_use(Slingshot) and can_use(Deku_Shield) and has_fire_source_with_torch",
    "Spirit Temple GS Lobby": "(is_child and can_child_attack and (Small_Key_Spirit_Temple, 5)) or (is_adult and (Hookshot or Hover_Boots or logic_spirit_lobby_jump) and ((Small_Key_Spirit_Temple, 3) or spirit_temple_shortcuts))",
    "Spirit Temple GS Metal Fence": "can_use(Boomerang)",  # the slingshot kills it and the grate is climbed, but the only way there is the bridge, which the boomerang alone lets down
    "GC GS Center Platform": "can_use(Hookshot)",
    "ZR GS Ladder": "is_child and at_night and can_child_attack",  # 0.9 m up: killed with the slingshot and walked into, in the game
    "Kak GS Watchtower": "is_child and at_night and (Slingshot or Boomerang or has_bombchus)",  # the boomerang alone took it in the game, in two throws
    "ZD GS Frozen Waterfall": "can_use(Hookshot) and at_night",
    "GF GS Archery Range": "can_use(Hookshot) and has_gerudo_membership and at_night",
    "GF GS Top Floor": "can_use(Longshot) and at_night",
    "Colossus GS Tree": "can_use(Longshot) and at_night",
    "Shadow Temple GS Falling Spikes Room": "can_use(Longshot)",
    "Shadow Temple GS Single Giant Pot": "can_use(Longshot)",
    "Shadow Temple GS Near Ship": "can_use(Distant_Scarecrow)",
})
# The Skulltula in the crate only shows once the child has blown the grotto open and beaten the plain one there.
out['events'].setdefault('HF Southeast Grotto', {})['HF Pond Grotto Skulltula Beaten'] = 'is_child and can_child_attack'
for g in ('HyruleField#gs#9047381233010434881', 'HyruleField#crates#14654205574115276454'):
    out['nodes'][g] = out['nodes'][g] + ['Souls|HF Pond Grotto Skulltula Beaten']
# In the basement under the pillar, beside the chest: Iron Boots and Hookshot, the Longshot is for the one at the top.
out['nodes']['WaterTemple#gs#16157272130665282352'] = ['Water Temple Central Pillar Chest']
# The pot beside the open grotto of the fortress: no need to do everything else there first.
out['nodes']['GerudoFortress#pots#16052743231004465758'] = ['Region|GF Entrances Behind Crates']

# The chest of arrows beside the turning room, past the four Poes: its name had it follow the chest of the eye switch.
out['nodes']['ForestTemple#9038700938965170329'] = ['Forest Temple Basement Chest']
# Fire Temple, by the place of the chests in the game's maps: the compass lies where the old game had the map (room 16, event
# FireTemple_GetMap: eye switch or sixth key), the map in the lower boulder maze (room 5, event FireTemple_GetCompass).
out['nodes']['FireTemple#16713240760352215634'] = ['Fire Temple Map Chest']
out['nodes']['FireTemple#3688520809244472975'] = ['Fire Temple Boulder Maze Lower Chest']
# Second reading of the remake's guides (1 January): Jabu-Jabu's map lies in the room of the water switch, before the boomerang; the
# red rupee, on the lower floor, is across a platform the boomerang stuns. Water Temple: cracked wall before the east chest, Longshot
# for the north one and the river. Shadow Temple: web on the door of the maze, locked north door, statue that falls with a bomb.
out['events'].setdefault('Jabu Jabus Belly Main', {})['Jabu Southeast Room Reach'] = 'can_use(Boomerang)'
out['nodes']['InsideJabuJabuBelly#14933854942830098290'] = ['Region|Jabu Jabus Belly Main']
for g in ('InsideJabuJabuBelly#3609242017501283521', 'InsideJabuJabuBelly#pots#11286310503376671564'):
    out['nodes'][g] = ['Souls|Jabu Southeast Room Reach']
out['events']['Water Temple Cracked Wall']['WT 2F East Room Chest Reach'] = 'can_blast_or_smash'
out['events']['Water Temple Central Bow Target']['WT 2F North Chest Reach'] = 'can_use(Longshot)'
out['events']['Shadow Temple Beyond Boat'].update({'Shadow Invisible Floor Master Chest Reach': 'has_fire_source',
    'Shadow Wood Spike Walls Left Chest Reach': '(Small_Key_Shadow_Temple, 5) and Bombs and can_use(Dins_Fire)'})
out['location_rules'].update({
    'Water Temple GS River': 'can_use(Hookshot) and Iron_Boots and (Zora_Tunic or logic_fewer_tunic_requirements)',
    'Shadow Temple GS Triple Giant Pot': 'has_fire_source',
    'Shadow Temple Boss Key Chest': 'can_use(Dins_Fire) and (Small_Key_Shadow_Temple, 5)',
})
out['exit_rules']['Shadow Temple Beyond Boat -> Shadow Temple Before Boss'] = 'Bow or can_blast_or_smash or shadow_temple_shortcuts'
# The chest behind the hidden hole, over Dead Hand: one walks around the hole, Dead Hand is not fought (three guides).
out['nodes']['BottomOfTheWell#6064359710907908886'] = ['Bottom of the Well Invisible Chest']
# Measured in the game's own maps (1 January): ranges of the hookshot (10 m), the Longshot (20) and the boomerang, what breaks each
# wall, where the locked doors are. Shadow Temple: fire or bombs for the web and the spiked boards, only bombs or the hammer for the
# statue, the one of the wind tunnel lies past the third door.
out['location_rules'].update({
    "ZD GS Frozen Waterfall": "can_use(Hookshot)",  # the game does not mark it as a night one
    "Deku Tree GS Compass Room": "can_use(Slingshot) or can_use(Boomerang) or has_bombchus",  # 0.8 m up, same way as the chests beside it
    "GF GS Top Floor": "can_use(Hookshot) and at_night",  # taken with it in the game
    "Colossus GS Tree": "(can_use(Hookshot) or can_use(Boomerang)) and at_night",
    "Shadow Temple GS Single Giant Pot": "at('Shadow Temple Wind Tunnel', True) and can_use(Hookshot)",
    "Shadow Temple GS Triple Giant Pot": "has_fire_source or has_explosives",
    "Shadow Temple Boss Key Chest": "(Small_Key_Shadow_Temple, 5) and (has_fire_source or has_explosives)",
})
out['exit_rules'].update({
    "Shadow Temple Beyond Boat -> Shadow Temple Before Boss": "can_blast_or_smash or shadow_temple_shortcuts",
    "Shadow Temple Before Boss -> Shadow Temple Boss Door": "(Small_Key_Shadow_Temple, 4)",
})
out['events'].setdefault("Shadow Temple Beyond Boat", {}).update({"Shadow Invisible Floor Master Chest Reach": "has_fire_source or has_explosives", "Shadow Wood Spike Walls Left Chest Reach": "(Small_Key_Shadow_Temple, 5) and (has_fire_source or has_explosives)"})

(here / 'data/tables/tracker_logic.json').write_text(json.dumps(out, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
pins = json.loads((src / 'tracker/map_pins.json').read_text(encoding='utf-8'))
(here / 'data/tables/map_pins.json').write_text(json.dumps({'source': out['source'], 'pins': pins['pins']}, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
print(len(nodes), 'nodes', len(out['label_rules']), len(out['label_locations']), len(out['label_guards']))
