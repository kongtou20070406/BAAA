import type { Team } from "./bindings/Team";
import type { PlayerStyle } from "../replay/theme";

type Roster = ReadonlyArray<{ id: number; team: Team | null }>;

export const allySlots = ["ally1", "ally2", "ally3", "ally4", "ally5"] as const;
export const enemySlots = ["enemy1", "enemy2", "enemy3", "enemy4", "enemy5"] as const;
export type PlayerColorSlot = "self" | typeof allySlots[number] | typeof enemySlots[number];
export const reportPlayerDefaults = {
  ally1: "#39ad72", ally2: "#26988e", ally3: "#8dbd45", ally4: "#76d9a3", ally5: "#bacd77",
  enemy1: "#ed5456", enemy2: "#ef805a", enemy3: "#bb3f62", enemy4: "#f49b9c", enemy5: "#cd6c98",
};

/** Assign slots from the complete roster so that report sorting and filters cannot recolor players. */
export function reportPlayerSlots(roster: Roster, selfId: number | null,
  referenceTeam: Team | null, extra: Roster = []): Map<number, PlayerColorSlot> {
  const ownTeam = roster.find(p => p.id === selfId)?.team ?? extra.find(p => p.id === selfId)?.team;
  const friendly = ownTeam === "alpha" || ownTeam === "bravo" ? ownTeam : referenceTeam === "bravo" ? "bravo" : "alpha";
  const slots = new Map<number, PlayerColorSlot>();
  let ally = 0, enemy = 0;
  // Assign report slots first. Replay-only players fill the remaining slots.
  for (const p of [...roster].sort((a,b) => a.id - b.id).concat([...extra].sort((a,b) => a.id - b.id))) {
    if (slots.has(p.id) || (p.team !== "alpha" && p.team !== "bravo")) continue;
    if (p.id === selfId) slots.set(p.id, "self");
    else if (p.team === friendly) slots.set(p.id, allySlots[ally++ % allySlots.length]);
    else slots.set(p.id, enemySlots[enemy++ % enemySlots.length]);
  }
  return slots;
}

export function reportPalette(roster: Roster, selfId: number | null, referenceTeam: Team | null,
  custom: Record<PlayerColorSlot, string> | null, teams: Record<"alpha" | "bravo", string>) {
  function stylesFor(players: Roster) {
    const slots = reportPlayerSlots(roster, selfId, referenceTeam, players === roster ? [] : players);
    const styles = new Map<number, PlayerStyle>();
    for (const { id, team } of players) {
      const slot = slots.get(id);
      if (!slot || (team !== "alpha" && team !== "bravo")) continue;
      const role = slot === "self" ? "self" : slot.startsWith("ally") ? "ally" : "enemy";
      const label = custom ? { self: "本机", ally: "队友", enemy: "对手" }[role] : team === "alpha" ? "Alpha" : "Bravo";
      styles.set(id, { role, label, color: custom?.[slot] ?? teams[team] });
    }
    return styles;
  }
  return { teams, stylesFor, teamColorsOnly: custom === null };
}
