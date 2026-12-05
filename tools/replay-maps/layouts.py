"""Evaluate the multiplayer mission's startup branches that change objective visibility."""

import operator
from collections import defaultdict, deque


def startup_layouts(graph, map_data):
    nodes = {n["id"]: n["nnKey"] for n in graph["b"]}
    props = {n["id"]: {p["k"]: p.get("v") for p in n.get("props_v2", [])} for n in graph["b"]}
    flow, inputs, upstream = defaultdict(list), {}, defaultdict(set)
    for edge in graph["c"]:
        src, port, dest, pin = (edge[k] for k in ("b", "d", "a", "c"))
        inputs[dest, pin] = (src, port)
        if pin.lower().startswith("in"):
            flow[src, port].append((dest, pin))
            upstream[dest].add(src)
    enters, exits = {}, {}
    for item in graph["d"]:
        parent, enter, leave = (item[k] for k in ("sa", "sb", "sc"))
        enters[parent], exits[leave] = enter, parent
        upstream[enter].add(parent)
        upstream[parent].add(leave)
    relevant = set()
    queue = [n for n, kind in nodes.items() if kind in ("objVisible2", "act_pz")]
    while queue:
        n = queue.pop()
        if n not in relevant:
            relevant.add(n)
            queue.extend(upstream[n])
    size_menu = map_data["lobbySizeOptions"]
    size_id = f"c{size_menu[0]['id']}" if size_menu else None
    compares = {"GreaterEqual": operator.ge, "LessEqual": operator.le, "Equal": operator.eq,
                "Greater": operator.gt, "Less": operator.lt}

    def evaluate(is_matchmaking, size, team_counts=None):
        visible = {z["uid"]: z["visibleOnLoad"] for z in map_data["objectives"]}
        area = map_data["initialPlayableZoneUid"]
        events, visited = deque(), set()

        def emit(n, port):
            events.extend((to, pin) for to, pin in flow[n, port] if to in relevant)

        def value(n, pin):
            if (n, pin) not in inputs:
                return float(props[n][pin])
            src, port = inputs[n, pin]
            kind = nodes[src]
            if kind == "getPblEnum" and props[src]["val"] == size_id:
                return size
            if kind == "node_isMM" and port == "isMM_match":
                return is_matchmaking
            if kind == "calc3" and port == "Plus":
                players = [inputs[src, p] for p in ("a", "B")]
                if all(nodes[i] == "Network Players" and k == "out_count" for i, k in players):
                    return sum(team_counts[props[i]["team"]] for i, _ in players)
            raise ValueError(f"Unrecognized layout input {n}.{pin} from {src}.{port}")

        for n, kind in nodes.items():
            if kind == "start":
                emit(n, "flow")
        while events:
            n, pin = events.popleft()
            if (n, pin) in visited:
                continue
            visited.add((n, pin))
            kind = nodes[n]
            if kind == "testCond2":
                emit(n, "FTrue" if value(n, "cond") else "FFalse")
            elif kind == "compare3":
                yes = compares[props[n]["CompareAB"]](value(n, "a"), value(n, "Signal_B"))
                emit(n, "true2" if yes else "false2")
            elif kind in ("subgraph", "subgraphExit"):
                target = enters[n] if kind == "subgraph" else exits[n]
                emit(target, "out" + pin.removeprefix("in"))
            elif kind in ("and3", "andx4"):
                if all(k in visited for k in inputs if k[0] == n and k[1].lower().startswith("in")):
                    emit(n, "true2")
            elif kind in ("objVisible2", "act_pz", "calc3", "delay"):
                if kind == "objVisible2":
                    uid = int(props[n]["oz2"].removeprefix("c"))
                    if uid:
                        if uid not in visible:
                            raise ValueError(f"Unknown objective {uid}")
                        visible[uid] = {"True": True, "False": False}[props[n]["isv"]]
                elif kind == "act_pz":
                    area = int(props[n]["Zone"].removeprefix("c"))
                emit(n, "out2")
            else:
                raise ValueError(f"Unhandled layout flow {n}: {kind}")
        return {"objectiveUids": [uid for uid in visible if visible[uid]], "playableZoneUid": area}

    result = {"matchmaking": evaluate(True, None)}
    if size_menu:
        for key, label in size_menu[0]["drpdV"].items():
            label = label.removeprefix("ui_lobby_Size_").lower()
            if label == "auto":
                team_ids = map_data["teamUids"]
                result["autoByAlphaBravoPlayers"] = {
                    f"{a}v{b}": evaluate(False, int(key), {f"c{team_ids[0]}": a, f"c{team_ids[1]}": b})
                    for a in range(1, 6) for b in range(1, 6)
                }
            else:
                result[label] = evaluate(False, int(key))
    return result
