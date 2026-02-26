SELECT score, datetime 
FROM splits INNER JOIN runs 
ON splits.run_id = runs.id 
WHERE run_id = ?1 AND category = ?2