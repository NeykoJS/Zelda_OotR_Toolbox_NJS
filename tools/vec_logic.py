"""Test vectors for the Rust logic engine: sweeps of the Python Logic (run from the Python source)."""
import json, random, sys
from oot_rando.logic.rules import Logic, vanilla_placements
from oot_rando.logic.world import World

data = World()
random.seed(7)
items = sorted(data.item_table)
cases = []
variants = [
    {},
    {'open_forest': 'open', 'open_door_of_time': True, 'shuffle_master_sword': True},
    {'spiritual_stones': 'song', 'logic_no_night_tokens_without_suns_song': True, 'trials': 0, 'dungeon_shortcuts': ['Deku Tree', 'Fire Temple']},
    {'starting_age': 'adult', 'bridge': 'stones', 'logic_tricks': ['logic_lost_woods_bridge', 'logic_deku_b1_skip']},
]
for settings in variants:
    logic = Logic(data, settings)
    placements = vanilla_placements(data, logic)
    for n in range(6):
        counts = {}
        for item in random.sample(items, random.randint(0, 60)):
            counts[item] = random.randint(1, 3)
        empty = {loc: None for loc in logic.location_names()}
        _, avail, _ = logic.sweep(empty, logic.new_state(counts))
        _, full, spheres = logic.sweep(placements, logic.new_state(counts))
        cases.append({'settings': settings, 'counts': counts, 'available': sorted(avail), 'vanilla': sorted(full),
                      'spheres': len(spheres)})
    cases[-1]['referenced'] = sorted(logic.referenced)
json.dump({'fingerprint': data.fingerprint(), 'cases': cases}, open(sys.argv[1], 'w'))
