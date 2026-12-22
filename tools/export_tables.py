"""Export the module-level constants (UPPER_CASE) of Python modules to JSON, for embedding in Rust.

Run from the Python source: PYTHONPATH=src python export_tables.py OUT_DIR module [module...]
Tuples become lists, sets become sorted lists, dicts with non-string keys become [[key, value]...]
lists under "__pairs__"."""
import importlib, json, re, sys
from pathlib import Path

def conv(v):
    if isinstance(v, bool) or v is None or isinstance(v, (int, float, str)):
        return v
    if isinstance(v, (list, tuple)):
        return [conv(x) for x in v]
    if isinstance(v, (set, frozenset)):
        return sorted((conv(x) for x in v), key=lambda x: json.dumps(x, sort_keys=True))
    if isinstance(v, dict):
        if all(isinstance(k, str) for k in v):
            return {k: conv(x) for k, x in v.items()}
        return {'__pairs__': [[conv(k), conv(x)] for k, x in v.items()]}
    if isinstance(v, re.Pattern):
        return {'__regex__': v.pattern}
    raise TypeError(type(v).__name__)

out = Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
for name in sys.argv[2:]:
    module = importlib.import_module('oot_rando.' + name)
    table, skipped = {}, []
    for key, value in vars(module).items():
        if not re.fullmatch(r'_?[A-Z][A-Z0-9_]*', key):
            continue
        try:
            table[key] = conv(value)
        except TypeError as e:
            skipped.append(f'{key}:{e}')
    (out / (name + '.json')).write_text(json.dumps(table, ensure_ascii=False, indent=0), encoding='utf-8')
    print(name, len(table), 'skipped:', skipped)
