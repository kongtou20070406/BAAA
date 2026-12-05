"""Replay the production CD check against an existing BAX SQLite archive (read-only)."""
import json
import os
from collections import Counter, defaultdict
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile

repo = Path(__file__).resolve().parents[1]
archive = Path(sys.argv[1]).resolve()
output = Path(sys.argv[2]).resolve()
output.parent.mkdir(parents=True, exist_ok=True)
if output == archive:
    raise ValueError("Choose a separate result file")
catalog = json.loads((repo / "crates/bax-core/src/loadout/catalog.json").read_bytes())
pairs = [{int(uid): cap for uid, cap in pair.items()} for pair in catalog["pairs"]]
fieldable = set().union(*(pair.keys() for pair in pairs))
db = sqlite3.connect(archive.as_uri() + "?mode=ro", uri=True)
db.execute("BEGIN")
# Use the latest observed session, including an unknown or unsupported version.
observation = db.execute("""
    SELECT game_version, COALESCE(ended_at, discovered_at)/1000 FROM matches
    ORDER BY COALESCE(ended_at, discovered_at) DESC, discovered_at DESC, id DESC
    LIMIT 1""").fetchone() or (None, 0)
query = """SELECT r.match_id,r.raw,m.game_version,m.self_id,m.rejoined,m.end_cause
           FROM match_reports r JOIN classified_reports v USING(match_id)
           LEFT JOIN matches m ON m.id=r.match_id WHERE v.mode='ranked'
           ORDER BY r.start_time DESC,r.match_id DESC"""
with tempfile.TemporaryDirectory() as directory:
    source = Path(directory) / "archive.ndjson"
    result = Path(directory) / "results.ndjson"
    with source.open("w", encoding="utf8") as stream:
        stream.write(json.dumps(observation) + "\n")
        for mid, raw, version, me, rejoined, cause in db.execute(query):
            match = json.loads(raw)["matchInfo"]
            local_dc = me if rejoined or cause == "connectionLost" else None
            stream.write(json.dumps([mid, version, local_dc, match], separators=(",", ":")) + "\n")
    db.close()
    env = dict(os.environ, BAX_CD_REPLAY_INPUT=str(source), BAX_CD_REPLAY_OUTPUT=str(result))
    subprocess.run(["cargo", "test", "-p", "bax-engine", "--lib", "labels::replay::replay_archive",
                    "--", "--ignored", "--exact", "--nocapture"], cwd=repo, env=env, check=True)
    totals = Counter()
    recent = defaultdict(list)
    hits = []
    score_cases = []
    eligible = defaultdict(set)
    for line in result.read_text(encoding="utf8").splitlines():
        row = json.loads(line)
        totals["rankedMatches"] += 1
        totals["versionMatched"] += row["supported"]
        matched = False
        for p in row["players"]:
            history = recent[p["player"]]
            if len(history) < 15:
                history.append(bool(p["hit"]))
            if row["supported"]:
                totals["skippedPlayerMatches" if p["sideSkipped"] else "checkedPlayerMatches"] += 1
                if not p["sideSkipped"]:
                    eligible[row["match"]].add(p["player"])
            if p["scoreExceeded"]:
                score_cases.append({"match": row["match"], "player": p["player"], "caveat": p["scoreCaveat"]})
            if p["hit"]:
                hits.append({"match":row["match"], "player":p["player"], **p["hit"], "detail":p["detail"]})
                matched = True
        totals["matchesWithHits"] += matched
    # Independently cross-check how many histories really had an inferable deck
    # and enough spawns to require replaying per-copy timers.
    with source.open(encoding="utf8") as stream:
        next(stream)  # Current session observation precedes the reports.
        for mid, _, _, match in map(json.loads, stream):
            for player in eligible.get(mid, ()):
                units = (match["Data"][str(player)].get("UnitData") or {}).values()
                counts = Counter(u["Id"] for u in units if u.get("Id") in fieldable)
                if not counts:
                    totals["noFieldableUnits"] += 1
                    continue
                allowed = [pair for pair in pairs if counts.keys() <= pair.keys()]
                if not allowed:
                    totals["noCompatibleDeck"] += 1
                    continue
                totals["compatibleDeck"] += 1
                if any(n > max(pair[uid] for pair in allowed) for uid, n in counts.items()):
                    totals["requiredTimelineCheck"] += 1
                raptors = [u for u in units if u.get("Id") == 297]
                if raptors and all(sorted(u.get("OptionIds") or []) == [1061, 1066] for u in raptors):
                    totals["raptorSamplePlayerMatches"] += 1
                    totals["raptorSampleSpawns"] += len(raptors)
                    totals["raptorSampleDeaths"] += sum(bool(u.get("DeathTime")) and not bool(u.get("WasRefunded")) for u in raptors)
                    totals["raptorSampleReturns"] += sum(bool(u.get("WasRefunded")) for u in raptors)
    totals.update(hitPlayerMatches=len(hits), uniquePlayersWithHits=len({h["player"] for h in hits}),
                  redRecent=sum(any(history) for history in recent.values()))
    totals["scoreExceeded"] = len(score_cases)
    totals["scoreWithDisconnectEvidence"] = sum(case["caveat"] is not None for case in score_cases)
    output.write_text(json.dumps({"counts":dict(totals),"hits":hits,"scoreCases":score_cases}, indent=2,ensure_ascii=False),encoding="utf8")
    print(dict(totals))
