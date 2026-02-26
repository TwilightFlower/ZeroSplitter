SELECT 
sum(CASE WHEN split_num <= ?2 THEN score ELSE 0 END) AS pace, 
sum(score) as total 
FROM splits JOIN runs ON splits.run_id = runs.id 
WHERE category = ?1 
GROUP BY run_id 
ORDER BY pace DESC