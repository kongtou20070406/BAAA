"""Build the BAX cooldown catalog from a versioned BA-Units output directory."""
import json
import sys
from collections import defaultdict
from itertools import combinations
from pathlib import Path

root = Path(sys.argv[1])
manifest = json.loads((root / "manifest.json").read_bytes())
if manifest["game_version"] != "1.2.2.1":
    raise ValueError("Verify the cooldown formula and version window before updating")

def table(name):
    return json.loads((root / "tables" / f"{name}.json").read_bytes())

units = {r["Id"]: r for r in table("Units")}
specs = table("Specializations")
availability = table("SpecializationAvailabilities")
transports = defaultdict(set)
for row in table("TransportAvailabilities"):
    transports[row["SpecializationAvailabilityId"]].add(row["UnitId"])

slot_fields = ["ReconSlots", "InfantrySlots", "CombatSlots", "SupportSlots",
               "LogisticsSlots", "HelicoptersSlots", "AirSlots"]
pairs = []
for left, right in combinations(specs, 2):
    if left["CountryId"] != right["CountryId"]:
        continue
    limits = {}
    carriers = defaultdict(lambda: defaultdict(list))
    for row in availability:
        if row["SpecializationId"] not in (left["Id"], right["Id"]):
            continue
        uid = row["UnitId"]
        copies = row["MaxAvailabilityXp0"]
        limits[uid] = max(limits.get(uid, 0), copies)
        for transport in transports[row["Id"]]:
            carriers[transport][units[uid]["CategoryType"]].append(copies)
    for uid, categories in carriers.items():
        for cat, hosts in categories.items():
            slots = min(7, left[slot_fields[cat]] + right[slot_fields[cat]])
            limits[uid] = limits.get(uid, 0) + sum(sorted(hosts, reverse=True)[:slots])
    pairs.append(limits)

mods = {m["Id"]: m for m in table("Modifications")}
options = {}
groups = defaultdict(set)
# BAX uses the ranked plane return floor even when STB omits the loadout.
# Recheck that floor if any unit or option can shorten the timer.
option_rows = table("Options")
if any(row["TimeModifierRefund"] < 0 for row in [*units.values(), *option_rows]):
    raise ValueError("Negative refund modifier requires per-loadout aircraft return bounds")

# Costs for the game's fifth-power sum, indexed by airframe and pylon. Only
# count selected mounts and unconditional top-level defaults. Unresolved
# mounts can shorten the estimate, so the result is a safe lower bound.
ammunition = {a["Id"]: a for a in table("Ammunitions")}
weapon_power = defaultdict(float)
for row in table("WeaponAmmunitions"):
    key = (row["UnitId"], row["WeaponId"])
    weapon_power[key] += row["Quantity"] * ammunition[row["AmmunitionId"]]["ResupplyTime"] ** 5
turret_weapons = defaultdict(list)
for row in table("TurretWeapons"):
    turret_weapons[row["TurretId"]].append(row["WeaponId"])

aircraft = {uid: [u["TimeModifierRefund"], 0] for uid, u in units.items() if u["CategoryType"] == 6}
selectable_mounts = defaultdict(set)
wing_options = {}
for row in option_rows:
    group = row["ModificationId"]
    uid = mods[group]["UnitId"]
    groups[uid].add(group)
    replace = row["ReplaceUnitId"]
    if uid in aircraft:
        if replace:
            raise ValueError("Resolve replacement airframe weapons before using this catalog")
        pylons = []
        for slot in range(21):
            turret = row[f"Turret{slot}Id"]
            if turret:
                selectable_mounts[uid].add(turret)
                power = sum(weapon_power[uid, weapon] for weapon in turret_weapons[turret])
                pylons.append([slot, power])
        if pylons or row["TimeModifierRefund"]:
            wing_options[row["Id"]] = [row["TimeModifierRefund"], pylons]
    # A replacement changes the base resurrection modifier, not the card price.
    modifier = units[replace]["TimeModifierResurrect"] if replace else None
    options[row["Id"]] = [uid, group, row["Cost"], row["TimeModifierResurrect"], modifier]
turrets = {t["Id"]: t for t in table("Turrets")}
for row in table("TurretUnits"):
    uid = row["UnitId"]
    turret = turrets[row["TurretId"]]
    if uid in aircraft and turret["IsDefault"] and not turret["ParentTurretId"]:
        if turret["Id"] not in selectable_mounts[uid]:
            aircraft[uid][1] += sum(weapon_power[uid, w] for w in turret_weapons[turret["Id"]])

catalog = {
    "units": {i: [u["HUDName"] or u["Name"], u["Cost"], u["TimeModifierResurrect"], len(groups[i])]
              for i, u in units.items()},
    "options": options, "pairs": pairs,
    "aircraft": aircraft, "wing_options": wing_options,
}
dest = Path(__file__).resolve().parents[1] / "crates/bax-core/src/loadout/catalog.json"
dest.parent.mkdir(exist_ok=True)
dest.write_text(json.dumps(catalog, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8")
