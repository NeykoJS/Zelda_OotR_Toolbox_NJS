"""OoT Remake world for Archipelago.

This file becomes ``oot_remake/__init__.py`` inside the ``.apworld`` built by
the OoT Randomizer application (``python -m oot_rando apworld``). It is never
imported by the application itself: it needs Archipelago's modules.

The logic, the item pool and the location list come from the application
(vendored under ``vendor/``) and from ``catalog.json``, built from the game of
whoever built the apworld. Generation writes one ``.aprmk`` patch per remake
player; the application turns it into the RomFS mod.
"""
import json
import os
import pkgutil
import sys
import zipfile
from dataclasses import make_dataclass

_VENDOR = os.path.join(os.path.dirname(__file__), 'vendor')
if _VENDOR not in sys.path:
    sys.path.append(_VENDOR)      # after Archipelago's own modules: it shadows none of them
import oot_rando as _vendored  # noqa: E402
if os.path.normcase(os.path.abspath(os.path.dirname(os.path.dirname(_vendored.__file__))))         != os.path.normcase(os.path.abspath(_VENDOR)):
    # Another copy of the application (another apworld version, an installed package)
    # was imported first: refuse rather than run its logic with this catalog.
    raise ImportError('OoT Remake: another copy of oot_rando is loaded (' + str(_vendored.__file__)
                      + '). Keep a single oot_remake.apworld in custom_worlds.')

from BaseClasses import Item, ItemClassification, Location, LocationProgressType, Region  # noqa: E402
from Options import (Choice, DeathLink, DefaultOnToggle, OptionError, OptionSet, PerGameCommonOptions,  # noqa: E402
                     StartInventoryPool, Toggle)
from worlds.AutoWorld import World  # noqa: E402

from oot_rando.archipelago import bridge  # noqa: E402

CATALOG = json.loads(pkgutil.get_data(__name__, 'catalog.json').decode('utf-8'))
SPECS = bridge.ap_option_specs()
GAME = bridge.GAME


def _option_class(spec):
    name = ''.join(part.title() for part in spec['name'].split('_'))
    attrs = {'__doc__': spec['help'] or spec['label'], 'display_name': spec['label'], '__module__': __name__}
    if spec['kind'] == 'bool':
        return type(name, (DefaultOnToggle if spec['default'] else Toggle,), attrs)
    if spec['kind'] == 'list':
        attrs.update(valid_keys=frozenset(spec['values']), default=frozenset(spec['default']))
        return type(name, (OptionSet,), attrs)
    for index, value in enumerate(spec['values']):
        attrs['option_' + bridge.ap_value_name(value)] = index
    attrs['default'] = spec['values'].index(spec['default'])
    return type(name, (Choice,), attrs)


OPTION_CLASSES = {spec['name']: _option_class(spec) for spec in SPECS}
for _cls in OPTION_CLASSES.values():
    globals()[_cls.__name__] = _cls
RemakeOptions = make_dataclass('RemakeOptions', [(name, cls) for name, cls in OPTION_CLASSES.items()]
                               + [('start_inventory_from_pool', StartInventoryPool), ('death_link', DeathLink)],
                               bases=(PerGameCommonOptions,))
RemakeOptions.__module__ = __name__

CLASSIFICATION = {'progression': ItemClassification.progression, 'useful': ItemClassification.useful,
                  'filler': ItemClassification.filler}


class RemakeItem(Item):
    game = GAME


class RemakeLocation(Location):
    game = GAME


class OoTRemakeWorld(World):
    """Ocarina of Time remake (Hookshot or emulator), glitchless logic of the OoT Randomizer application."""

    game = GAME
    options_dataclass = RemakeOptions
    options: RemakeOptions
    topology_present = False
    item_name_to_id = bridge.item_ids(CATALOG)
    location_name_to_id = bridge.location_ids(CATALOG)

    def generate_early(self):
        values = {}
        for spec in SPECS:
            option = getattr(self.options, spec['name'])
            if spec['kind'] == 'list':
                values[spec['name']] = tuple(v for v in spec['values'] if v in option.value)
            else:
                values[spec['name']] = bool(option.value) if spec['kind'] == 'bool' else spec['values'][option.value]
        seed_key = f'archipelago|{self.multiworld.seed_name}|{self.player}'
        try:
            self.remake = bridge.PlayerWorld(CATALOG, values, seed_key)
        except ValueError as error:
            raise OptionError(f'{GAME} ({self.player_name}): {error}') from error
        error = self.remake.starting_error(dict(self.options.start_inventory.value),
                                           dict(self.options.start_inventory_from_pool.value))
        if error:
            raise OptionError(f'{GAME} ({self.player_name}): {error}')
        # Dungeon-bound keys are generic actors of this game: they stay here.
        self.options.local_items.value |= self.remake.local_only

    def create_regions(self):
        menu = Region('Menu', self.player, self.multiworld)
        remake, player = self.remake, self.player
        for gid in sorted(remake.names):
            name = remake.names[gid]
            location = RemakeLocation(player, name, self.location_name_to_id[name], menu)
            location.access_rule = lambda state, gid=gid: remake.reachable(gid, state.prog_items[player])
            if not remake.in_logic[gid]:
                # Outside the remake logic (no reliable AP match): filler only.
                location.progress_type = LocationProgressType.EXCLUDED
            location.item_rule = lambda item, gid=gid: remake.can_hold(
                gid, item.name if item.player == player and item.game == GAME else None)
            menu.locations.append(location)
        self.multiworld.regions.append(menu)

    def create_item(self, name):
        remake = getattr(self, 'remake', None)
        kind = remake.classification(name) if remake else (
            'filler' if name.startswith(bridge.FILLER) else 'progression')
        return RemakeItem(name, CLASSIFICATION[kind], self.item_name_to_id[name], self.player)

    def create_items(self):
        for name in self.remake.pool:
            self.multiworld.itempool.append(self.create_item(name))

    def get_filler_item_name(self):
        return 'Rupee (1)'   # green rupee, like the pool balance (full_randomizer.balance_pool)

    def set_rules(self):
        remake, player = self.remake, self.player
        self.multiworld.completion_condition[player] = lambda state: remake.reach(state.prog_items[player])[1]

    def pre_fill(self):
        """Dungeon-bound items first, inside their dungeon (like the built-in fill)."""
        from Fill import FillError, fill_restrictive
        restricted = [i for i in self.multiworld.itempool
                      if i.player == self.player and i.name in self.remake.restricted]
        if not restricted:
            self._fill_narrow_places()
            return self._fill_alone()
        for item in restricted:
            self._take(item)
        progression = [i for i in restricted if i.advancement]
        if progression:
            free, state = self.multiworld.get_unfilled_locations(self.player), self.multiworld.get_all_state(False)
            # A key ring can take the place its own boss key needs (Volvagia's heart, behind the boss
            # door): a dungeon has few places, so the draw is made again.
            for left in reversed(range(self.DUNGEON_DRAWS)):
                locations, items = list(free), list(progression)
                self.random.shuffle(locations)
                if left < self.DUNGEON_DRAWS - 1:
                    self.random.shuffle(items)
                try:
                    fill_restrictive(self.multiworld, state, locations, items, single_player_placement=True,
                                     lock=True, allow_excluded=False, name=f'{GAME} dungeon items')
                    break
                except FillError:
                    if not left:
                        raise
                    for location in free:
                        if location.item:
                            location.item.location = location.item = None
                            location.locked = False
        for item in [i for i in restricted if not i.advancement]:
            free = [loc for loc in self.multiworld.get_unfilled_locations(self.player)
                    if loc.can_fill(self.multiworld.state, item, False)]
            if not free:
                raise FillError(f'{GAME}: no free location for {item.name}.')
            junk = [loc for loc in free if loc.progress_type == LocationProgressType.EXCLUDED]
            self.random.choice(junk or free).place_locked_item(item)
        self._fill_narrow_places()
        self._fill_alone()

    def _take(self, item):
        """This very item out of the pool: ``list.remove`` takes the first one of the same name."""
        pool = self.multiworld.itempool
        del pool[next(k for k, other in enumerate(pool) if other is item)]

    DUNGEON_DRAWS = 100
    NARROW = 10

    def _fill_narrow_places(self):
        """Places that can give almost no filler of the pool (adult start: the Master Sword and
        Rauru's Gift, green rupees only) take an item now: Archipelago fills the last places
        without looking for the few items they accept, and the generation would fail."""
        from Fill import fill_restrictive
        world, remake = self.multiworld, self.remake
        for location in world.get_unfilled_locations(self.player):
            gid = remake.gids.get(location.name)
            mine = [i for i in world.itempool if i.player == self.player]
            if gid is None or sum(not i.advancement and remake.can_hold(gid, i.name) for i in mine) > self.NARROW:
                continue
            fits = [i for i in mine if remake.can_hold(gid, i.name)
                    and not (i.advancement and location.progress_type == LocationProgressType.EXCLUDED)]
            self.random.shuffle(fits)
            # A few draws among all the items it can give, then any item without importance.
            for item in fits[:5] + [i for i in fits if not i.advancement]:
                self._take(item)
                if not item.advancement:
                    location.place_locked_item(item)
                    break
                left = [item]
                fill_restrictive(world, world.get_all_state(False), [location], left, single_player_placement=True,
                                 lock=True, allow_partial=True, name=f'{GAME} narrow places')
                if not left:
                    break
                world.itempool.append(item)

    ALONE_DRAWS = 30

    def _fill_alone(self):
        """Link alone in the multiworld: few places are open at first, above all for an adult start or
        with the songs kept among themselves, and the main fill can run out of them (« No more spots
        to place »), with no second try. The same fill is made here for the important items, and drawn
        again when it fails; Archipelago then places the rest."""
        world = self.multiworld
        if world.players > 1:
            return
        if (world.early_items[self.player] or world.local_early_items[self.player]
                or self.options.priority_locations.value):
            return  # The player's own wishes: only the main fill knows them.
        from Fill import FillError, fill_restrictive, sweep_from_pool
        items = [i for i in world.itempool if i.advancement]
        free = world.get_unfilled_locations(self.player)
        for _ in range(self.ALONE_DRAWS):
            pool, locations = list(items), list(free)
            self.random.shuffle(pool)
            self.random.shuffle(locations)
            try:
                fill_restrictive(world, sweep_from_pool(world.state), locations, pool, single_player_placement=True,
                                 allow_excluded=False, name=f'{GAME} alone')
            except FillError:
                pass
            if all(i.location and i.location.item is i for i in items):
                for item in items:
                    self._take(item)
                return
            for location in free:
                location.item = None
            for item in items:
                item.location = None
        raise FillError(f"{GAME} ({self.player_name}): trop peu de lieux ouverts au début avec ces "
                        f"réglages. Relance la génération, ou mélange plus de lieux. / Too few places "
                        f"open at first with these settings. Generate again, or shuffle more places.",
                        multiworld=world)

    def _spheres(self):
        """gid → sphere of the multiworld playthrough (reachable locations only)."""
        result = {}
        for index, sphere in enumerate(self.multiworld.get_spheres()):
            for location in sphere:
                if location.player == self.player and location.name in self.remake.gids:
                    result[self.remake.gids[location.name]] = index
        return result

    def generate_output(self, output_directory):
        remake, multiworld = self.remake, self.multiworld
        sphere_of = self._spheres()
        placements = {}
        for gid, name in remake.names.items():
            item = multiworld.get_location(name, self.player).item
            own = item.player == self.player and item.game == GAME
            if not remake.can_hold(gid, item.name if own else None):
                raise Exception(f'{GAME}: {item.name} cannot be given by {name}.')
            placements[gid] = {'item': item.name, 'own': own, 'player': multiworld.get_player_name(item.player),
                               'game': item.game, 'progression': bool(item.advancement),
                               'sphere': sphere_of.get(gid)}
        remote = [{'item': loc.item.name, 'location': loc.name, 'player': multiworld.get_player_name(loc.player)}
                  for loc in multiworld.get_locations()
                  if loc.item and loc.address is not None and loc.item.player == self.player
                  and loc.player != self.player]
        precollected = [item.name for item in multiworld.precollected_items[self.player]]
        patch = remake.patch(placements, remote, multiworld.seed_name, self.player_name, self.player,
                             CATALOG['game_build'], precollected)
        # Nothing of the seed depends on it: only the Toolbox reads it, once connected.
        patch['death_link'] = bool(self.options.death_link.value)
        path = os.path.join(output_directory, multiworld.get_out_file_name_base(self.player) + bridge.PATCH_SUFFIX)
        # A zip with this manifest is what Archipelago's website recognises as a player's file:
        # the room page then offers it for download, and writes the server's address in it.
        # Written here rather than with worlds.Files.APPlayerContainer, which older versions lack.
        manifest = {'game': GAME, 'player': self.player, 'player_name': self.player_name, 'server': '',
                    'patch_file_ending': bridge.PATCH_SUFFIX, 'version': 7, 'compatible_version': 7}
        with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as container:
            container.writestr('archipelago.json', json.dumps(manifest))
            container.writestr('patch.json', json.dumps(patch, ensure_ascii=False))

    def fill_slot_data(self):
        return {'patch_version': bridge.PATCH_VERSION, 'scan': CATALOG['scan'], 'seed_key': self.remake.seed_key}
