SELECT sum(score) as total_score, run_id, runs.datetime
FROM splits INNER JOIN runs
ON splits.run_id = runs.id
WHERE category = ?1
GROUP BY run_id
ORDER BY total_score DESC