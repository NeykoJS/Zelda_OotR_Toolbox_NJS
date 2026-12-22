import json, sys
import oot_rando.logic.rando_options as r
from oot_rando.game.randomizer_categories import CATEGORIES
out = []
for o in r.OPTIONS:
    vals = None
    if o.values is not None:
        if o.kind == 'bool':
            vals = [[v, None, reason] for v, reason in o.values]
        else:
            vals = [list(v) for v in o.values]
    out.append(dict(name=o.name, tab=o.tab, label=o.label, values=vals, default=o.default, help=o.help, kind=o.kind,
                    minimum=o.minimum, maximum=o.maximum, supported_ints=list(o.supported_ints), experimental=list(o.experimental)))
data = dict(options=out, tabs=list(r.TABS), out_of_scope=r.OUT_OF_SCOPE, unrecorded=r.UNRECORDED,
            startable=list(r.STARTABLE_ITEMS), max_start=r.MAX_START_COUNT, key_ring_dungeons=list(r.KEY_RING_DUNGEONS),
            presets=r.PRESETS, remake_only=list(r.REMAKE_ONLY), category_options={k: [list(x) for x in v] for k, v in r.CATEGORY_OPTIONS.items()},
            categories=CATEGORIES, no_adapter=r.NO_ADAPTER)
json.dump(data, open(sys.argv[1], 'w'), ensure_ascii=False, indent=1)
