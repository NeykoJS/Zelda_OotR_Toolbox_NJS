import json, sys
from oot_rando.randomizer.randomizer_core import Settings, settings_identity, placements_for
from oot_rando.logic import rando_options as r
from oot_rando.game.randomizer_categories import CATEGORIES
cases = []
s = Settings(seed='hello'); cases.append(s)
s = Settings(seed='Zelda é', excluded_checks=['4555665598794293658'], skip_locked_cutscenes=True); cases.append(s)
s = Settings(seed='full', randomize_chests=False, full=r.defaults()); cases.append(s)
s = Settings(seed='every', randomize_chests=False, full=r.preset('everything'), skulltulas_always_present=True); cases.append(s)
v = r.preset('everything'); v['key_rings']='choose'; v['key_rings_list']=['Water Temple','Forest Temple']; v['start_inventory_from_pool']={'Bow':1,'Bomb Bag':2}
s = Settings(seed='kr', randomize_chests=False, full=v, categories=dict(dict.fromkeys(CATEGORIES, False), pots=False, rocks=False, crates=True)); cases.append(s)
out = []
for s in cases:
    d = s.to_dict()
    out.append({'dict': d, 'identity': settings_identity(s), 'placements': {str(k): v for k, v in placements_for(s).items()},
                'canonical': json.dumps({'generator': '0.12.23', 'adapter': 'ap-glitchless-v5', 'settings': d}, ensure_ascii=False, sort_keys=True, separators=(',', ':'))})
json.dump(out, open(sys.argv[1], 'w'), ensure_ascii=False)
