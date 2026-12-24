-- Make maNguonDuLieu nullable for all tables
-- Generated 2026-12-22

DO $$
DECLARE
  r RECORD;
BEGIN
  FOR r IN
    SELECT
      table_schema,
      table_name
    FROM information_schema.columns
    WHERE column_name = 'maNguonDuLieu'
      AND is_nullable = 'NO'
      AND table_schema IN ('nvicc_core', 'nvicc_ds', 'cdbvn_kchtdb')
    ORDER BY table_schema, table_name
  LOOP
    EXECUTE format('ALTER TABLE %I.%I ALTER COLUMN "maNguonDuLieu" DROP NOT NULL',
                   r.table_schema, r.table_name);
    RAISE NOTICE 'Altered %.%', r.table_schema, r.table_name;
  END LOOP;
END $$;
