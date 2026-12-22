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
# The other underwater chest of the well: the water goes down with Zelda's Lullaby.
out['nodes']['BottomOfTheWell#12988877782812797760'] = ['Bottom of the Well Underwater Left Chest']
# The chest past Dead Hand's hall (room 11) has no rule in OotrR: it lies between the Lens of Truth
# chest and the hidden one, so it asks for what both ask. Never shown as possible too early.
out['nodes']['BottomOfTheWell#6064359710907908886'] = ['Bottom of the Well Lens of Truth Chest', 'Bottom of the Well Invisible Chest']
(here / 'data/tables/tracker_logic.json').write_text(json.dumps(out, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
pins = json.loads((src / 'tracker/map_pins.json').read_text(encoding='utf-8'))
(here / 'data/tables/map_pins.json').write_text(json.dumps({'source': out['source'], 'pins': pins['pins']}, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
print(len(nodes), 'nodes', len(out['label_rules']), len(out['label_locations']), len(out['label_guards']))
