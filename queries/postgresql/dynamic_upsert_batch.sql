SELECT result
FROM public.dynamic_upsert_batch({{operations}}::jsonb) AS result