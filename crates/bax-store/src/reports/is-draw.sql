CASE WHEN r.winner IS NULL AND json_valid(r.raw)
     THEN COALESCE((r.raw ->> '$.matchInfo.WinnerTeam') = 101 AND (r.raw ->> '$.matchInfo.VictoryLevel') = 40, 0)
     ELSE 0 END
