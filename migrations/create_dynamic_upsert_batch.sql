CREATE OR REPLACE FUNCTION public.dynamic_upsert_batch(
  p_operations jsonb
) RETURNS SETOF jsonb
LANGUAGE plpgsql
SET statement_timeout = '300s'
AS $$
DECLARE
  v_op jsonb;
  v_schema text;
  v_table text;
  v_full_table text;
  v_payload jsonb;
  v_conflict_arr text[];
  v_non_conflict_cols text[];
  v_insert_cols text;
  v_select_cols text;
  v_join_cond text;
  v_conflict_targets text;
  v_updates text;
  v_sql text;
  v_res jsonb;
  v_debug RECORD;
  v_sorted_ops jsonb[];
  v_current_depth int;
  v_max_iterations int := 50;
  v_is_junction boolean;
  v_fk_lookup_sql text;
  v_transformed_payload jsonb;
  v_row jsonb;
  v_cleaned_row jsonb;
  v_table_prefix text;
  v_table_name text;
  v_fk_rec RECORD;
BEGIN
  SET CONSTRAINTS ALL DEFERRED;

  -- Store upserted results for FK lookup
  CREATE TEMP TABLE IF NOT EXISTS upsert_results (
    full_table_name text PRIMARY KEY,
    result_rows jsonb
  ) ON COMMIT DROP;

  -- Build dependency graph in temp table
  CREATE TEMP TABLE IF NOT EXISTS op_deps (
    idx int,
    op jsonb,
    full_name text,
    depends_on text[],
    depth int DEFAULT NULL
  ) ON COMMIT DROP;

  -- Populate dependencies
  INSERT INTO op_deps (idx, op, full_name, depends_on)
  WITH op_tables AS (
    SELECT
      value AS op,
      idx,
      split_part(value->>'table_name', '.', 1) AS schema_name,
      split_part(value->>'table_name', '.', 2) AS table_name
    FROM jsonb_array_elements(p_operations) WITH ORDINALITY AS t(value, idx)
  )
  SELECT
    op.idx,
    op.op,
    op.schema_name || '.' || op.table_name AS full_name,
    COALESCE(array_agg(
      fn.nspname || '.' || fc.relname
    ) FILTER (WHERE con.conname IS NOT NULL
      AND EXISTS (
        SELECT 1 FROM op_tables op2
        WHERE op2.schema_name = fn.nspname
          AND op2.table_name = fc.relname
      )
    ), ARRAY[]::text[]) AS depends_on
  FROM op_tables op
  LEFT JOIN pg_class tc ON tc.relname = op.table_name
  LEFT JOIN pg_namespace tn ON tn.oid = tc.relnamespace AND tn.nspname = op.schema_name
  LEFT JOIN pg_constraint con ON con.conrelid = tc.oid AND con.contype = 'f'
  LEFT JOIN pg_class fc ON fc.oid = con.confrelid
  LEFT JOIN pg_namespace fn ON fn.oid = fc.relnamespace
  GROUP BY op.idx, op.op, op.schema_name, op.table_name;

  -- Iteratively assign depths
  v_current_depth := 0;

  -- Level 0: no dependencies
  UPDATE op_deps SET depth = 0 WHERE array_length(depends_on, 1) IS NULL;

  -- Level 1+: iterate until all assigned or hit limit
  LOOP
    EXIT WHEN NOT EXISTS (SELECT 1 FROM op_deps WHERE depth IS NULL);
    EXIT WHEN v_current_depth >= v_max_iterations;

    v_current_depth := v_current_depth + 1;

    -- Assign depth to tables whose ALL dependencies have depth assigned
    UPDATE op_deps d1
    SET depth = v_current_depth
    WHERE d1.depth IS NULL
      AND NOT EXISTS (
        SELECT 1 FROM unnest(d1.depends_on) dep
        LEFT JOIN op_deps d2 ON d2.full_name = dep
        WHERE d2.depth IS NULL
      );
  END LOOP;

  -- Any remaining (circular deps) get max depth
  UPDATE op_deps SET depth = v_current_depth + 1 WHERE depth IS NULL;

  -- Process in sorted order
  FOR v_op IN
    SELECT op FROM op_deps ORDER BY depth ASC, idx
  LOOP
    v_full_table := v_op->>'table_name';
    RAISE NOTICE 'Processing table: %', v_full_table;

    -- Check if junction table (contains _ds_)
    v_is_junction := position('_ds_' in v_full_table) > 0;

    -- Parse schema.table
    IF position('.' in v_full_table) > 0 THEN
      v_schema := split_part(v_full_table, '.', 1);
      v_table := split_part(v_full_table, '.', 2);
    ELSE
      v_schema := COALESCE(v_op->>'schema_name', 'public');
      v_table := v_full_table;
    END IF;

    v_payload := v_op->'payload';

    IF v_payload IS NULL OR jsonb_array_length(v_payload) = 0 THEN
      RETURN NEXT jsonb_build_object('table', v_full_table, 'conflict_used', NULL, 'rows', '[]'::jsonb);
      CONTINUE;
    END IF;

    -- Transform FK references for ALL tables (not just junction tables)
    v_transformed_payload := '[]'::jsonb;

    -- Debug: log all payload keys
    RAISE NOTICE 'Table %, payload keys: %', v_full_table, (SELECT array_agg(key) FROM jsonb_each_text(v_payload->0));

    FOR v_row IN SELECT * FROM jsonb_array_elements(v_payload)
    LOOP
      v_cleaned_row := v_row;

      -- Debug: log all FK constraints for this table
      RAISE NOTICE '  FK constraints: %', (
        SELECT array_agg(fc.relname || ' (' || a_local.attname || ')')
        FROM pg_class tc
        JOIN pg_namespace tn ON tn.oid = tc.relnamespace AND tn.nspname = v_schema
        JOIN pg_constraint con ON con.conrelid = tc.oid AND con.contype = 'f'
        JOIN pg_class fc ON fc.oid = con.confrelid
        JOIN pg_attribute a_local ON a_local.attrelid = tc.oid AND a_local.attnum = con.conkey[1]
        WHERE tc.relname = v_table
      );

      -- Find FK columns that reference other tables
      FOR v_debug IN
        SELECT
          kv.key AS payload_key,
          kv.value::text AS payload_value,
          (v_row->kv.key) AS payload_value_json,
          con.conname,
          a_local.attname AS fk_column,
          a_ref.attname AS ref_column,
          fn.nspname || '.' || fc.relname AS ref_table,
          fc.relname AS ref_table_name
        FROM jsonb_each(v_row) kv
        JOIN pg_class tc ON tc.relname = v_table
        JOIN pg_namespace tn ON tn.oid = tc.relnamespace AND tn.nspname = v_schema
        JOIN pg_constraint con ON con.conrelid = tc.oid AND con.contype = 'f'
        JOIN pg_class fc ON fc.oid = con.confrelid
        JOIN pg_namespace fn ON fn.oid = fc.relnamespace
        JOIN pg_attribute a_local ON a_local.attrelid = tc.oid AND a_local.attnum = con.conkey[1]
        JOIN pg_attribute a_ref ON a_ref.attrelid = fc.oid AND a_ref.attnum = con.confkey[1]
        WHERE kv.key = a_local.attname  -- Exact match: "maBanGhi"
           OR kv.key LIKE '%_' || a_local.attname  -- Pattern match: "TableName_maBanGhi"
      LOOP
        RAISE NOTICE '  Checking FK: key=%, value=%, ref_table=%', v_debug.payload_key, v_debug.payload_value, v_debug.ref_table;
        DECLARE
          v_lookup_value text;
          v_unique_cols text[];
          v_where_clause text;
          BEGIN
            RAISE NOTICE '    DEBUG: payload_value type=%, value=%, starts with _temp_id=%',
              pg_typeof(v_debug.payload_value),
              v_debug.payload_value,
              (v_debug.payload_value LIKE '_temp_id:%');
            -- Find UNIQUE columns in referenced table, prefer non-maBanGhi columns
            SELECT array_agg(a.attname ORDER BY u.ord)
            INTO v_unique_cols
            FROM pg_index i
            JOIN pg_class t ON i.indrelid = t.oid
            JOIN pg_namespace n ON t.relnamespace = n.oid
            CROSS JOIN LATERAL unnest(i.indkey) WITH ORDINALITY AS u(attnum, ord)
            JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = u.attnum
            WHERE n.nspname = v_schema
              AND t.relname = v_debug.ref_table_name
              AND i.indisunique = true
              AND i.indpred IS NULL
              AND NOT i.indisprimary
            GROUP BY i.indexrelid
            ORDER BY
              CASE WHEN bool_or(a.attname IN ('maBanGhi', 'id')) THEN 1 ELSE 0 END ASC,  -- Non-maBanGhi/id first
              array_length(array_agg(a.attname), 1) ASC
            LIMIT 1;

            IF v_unique_cols IS NULL THEN
              -- Fallback to PK if no UNIQUE index
              SELECT array_agg(a.attname ORDER BY u.ord)
              INTO v_unique_cols
              FROM pg_index i
              JOIN pg_class t ON i.indrelid = t.oid
              JOIN pg_namespace n ON t.relnamespace = n.oid
              CROSS JOIN LATERAL unnest(i.indkey) WITH ORDINALITY AS u(attnum, ord)
              JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = u.attnum
              WHERE n.nspname = v_schema
                AND t.relname = v_debug.ref_table_name
                AND i.indisprimary = true
              GROUP BY i.indexrelid;
            END IF;

            IF v_unique_cols IS NOT NULL THEN
              -- Check if we have this table in upsert_results (from same batch)
              DECLARE
                v_result_row jsonb;
                v_business_key_value text;
                v_temp_id text;
                v_seed_code text;
                v_table_prefix text;
              BEGIN
                -- Check if payload value starts with SEED_ (simplified: no prefix, just SEED code)
                IF v_debug.payload_value::text ~ '^"?SEED_' THEN
                  RAISE NOTICE '    -> Entered SEED_ branch (value=%)', v_debug.payload_value;
                  -- Extract SEED_XXX_NNN from payload value
                  v_seed_code := trim(both '"' from v_debug.payload_value::text);
                  v_temp_id := v_seed_code;
                  RAISE NOTICE '    -> SEED code for exact match: %', v_temp_id;
                END IF;

                -- If we have SEED code, do temp_id lookup
                IF v_temp_id IS NOT NULL THEN
                  DECLARE
                    v_parent_fk_value text;
                  BEGIN
                    -- Exact _temp_id match in JSONB array (no LIKE pattern, just exact match)
                    SELECT elem->>v_debug.ref_column
                    INTO v_parent_fk_value
                    FROM upsert_results,
                         jsonb_array_elements(result_rows) elem
                    WHERE elem->>'_temp_id' = v_temp_id
                    LIMIT 1;

                    IF v_parent_fk_value IS NOT NULL THEN
                      -- Use looked-up FK column value
                      v_lookup_value := v_parent_fk_value;
                      RAISE NOTICE '    Direct temp_id lookup: _temp_id=% -> %=%',
                        v_temp_id, v_debug.ref_column, v_lookup_value;
                    ELSE
                      -- Fallback: query database for parent row with matching _temp_id
                      v_table_prefix := split_part(v_debug.ref_table, '.', 1);
                      v_table_name := split_part(v_debug.ref_table, '.', 2);

                      EXECUTE format('SELECT %I::text FROM %I.%I WHERE "_temp_id" = %L LIMIT 1',
                        v_debug.ref_column, v_table_prefix, v_table_name, v_temp_id)
                      INTO v_lookup_value;

                      IF v_lookup_value IS NOT NULL THEN
                        RAISE NOTICE '    Database fallback lookup: _temp_id=% -> %=%',
                          v_temp_id, v_debug.ref_column, v_lookup_value;
                      ELSE
                        RAISE NOTICE '    temp_id lookup failed: _temp_id=% not found in upsert_results or database',
                          v_temp_id;
                      END IF;
                    END IF;
                  END;
                ELSE
                  -- Normal single key match
                  FOR v_result_row IN
                    SELECT jsonb_array_elements(result_rows)
                    FROM upsert_results
                    WHERE full_table_name = v_debug.ref_table
                  LOOP
                    v_business_key_value := v_result_row->>v_unique_cols[1];

                    IF v_business_key_value = v_debug.payload_value::text THEN
                      v_lookup_value := v_result_row->>v_debug.ref_column;

                      IF v_lookup_value IS NULL OR v_lookup_value = 'null' THEN
                        IF v_debug.ref_column = v_unique_cols[1] THEN
                          v_lookup_value := v_business_key_value;
                        ELSE
                          v_lookup_value := v_result_row->>'id';
                        END IF;
                      END IF;

                      RAISE NOTICE '    Batch lookup: %[%=%] -> % = %',
                        v_debug.ref_table, v_unique_cols[1], v_debug.payload_value, v_debug.ref_column, v_lookup_value;
                      EXIT;
                    END IF;
                  END LOOP;
                END IF;
              END;

              IF v_lookup_value IS NULL THEN
                -- Lookup from actual table in DB
                BEGIN
                  v_where_clause := format('%I = %L', v_unique_cols[1], v_debug.payload_value::text);

                  EXECUTE format(
                    'SELECT %I::text FROM %I.%I WHERE %s LIMIT 1',
                    v_debug.ref_column,
                    v_schema,
                    v_debug.ref_table_name,
                    v_where_clause
                  ) INTO v_lookup_value;

                  IF v_lookup_value IS NOT NULL THEN
                    RAISE NOTICE '    DB lookup: %[%=%] -> % = %',
                      v_debug.ref_table, v_unique_cols[1], v_debug.payload_value, v_debug.ref_column, v_lookup_value;
                  END IF;
                EXCEPTION
                  WHEN invalid_text_representation OR foreign_key_violation THEN
                    -- Type mismatch (e.g., UUID column with string value) or missing parent
                    RAISE WARNING '    Could not lookup FK value for %=% in table %.% (type mismatch or missing parent)',
                      v_debug.payload_key, v_debug.payload_value, v_schema, v_debug.ref_table_name;
                    v_lookup_value := NULL;
                END;
              END IF;

              IF v_lookup_value IS NOT NULL THEN
                -- Remove table name key, add actual FK column
                v_cleaned_row := v_cleaned_row - v_debug.payload_key;
                v_cleaned_row := jsonb_set(
                  v_cleaned_row,
                  ARRAY[v_debug.fk_column],
                  to_jsonb(v_lookup_value)
                );
                RAISE NOTICE '  Transformed FK: % -> % = %', v_debug.payload_key, v_debug.fk_column, v_lookup_value;

                -- If parent table has maBanGhi PK and payload doesn't have it, add it
                IF NOT v_cleaned_row ? 'maBanGhi' AND v_debug.fk_column != 'maBanGhi' THEN
                  DECLARE
                    v_parent_ma_ban_ghi text;
                  BEGIN
                    -- Lookup maBanGhi from parent using same business key
                    EXECUTE format(
                      'SELECT "maBanGhi"::text FROM %I.%I WHERE %I = %L LIMIT 1',
                      v_schema,
                      v_debug.ref_table_name,
                      v_unique_cols[1],
                      v_debug.payload_value::text
                    ) INTO v_parent_ma_ban_ghi;

                    IF v_parent_ma_ban_ghi IS NOT NULL THEN
                      v_cleaned_row := jsonb_set(
                        v_cleaned_row,
                        ARRAY['maBanGhi'],
                        to_jsonb(v_parent_ma_ban_ghi)
                      );
                      RAISE NOTICE '  Added parent maBanGhi: %', v_parent_ma_ban_ghi;
                    END IF;
                  EXCEPTION WHEN OTHERS THEN
                    -- Parent table may not have maBanGhi column - ignore
                    NULL;
                  END;
                END IF;
              ELSE
                RAISE WARNING '  Could not lookup FK value for %=% in table %', v_debug.payload_key, v_debug.payload_value, v_debug.ref_table;
              END IF;
            END IF;
          END;
        END LOOP;

        v_transformed_payload := v_transformed_payload || jsonb_build_array(v_cleaned_row);
      END LOOP;

      v_payload := v_transformed_payload;

      -- Post-process: Fill missing FK columns from related FKs
      v_transformed_payload := '[]'::jsonb;
      FOR v_row IN SELECT * FROM jsonb_array_elements(v_payload)
      LOOP
        v_cleaned_row := v_row;

        -- Get all FK constraints for this table
        FOR v_fk_rec IN
          SELECT
            a.attname AS fk_column,
            cn.nspname AS ref_schema,
            ct.relname AS ref_table
          FROM pg_constraint c
          JOIN pg_namespace n ON c.connamespace = n.oid
          JOIN pg_class t ON c.conrelid = t.oid
          JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = ANY(c.conkey)
          JOIN pg_class ct ON c.confrelid = ct.oid
          JOIN pg_namespace cn ON ct.relnamespace = cn.oid
          WHERE n.nspname = v_schema
            AND t.relname = v_table
            AND c.contype = 'f'
        LOOP
          -- If FK column missing in payload
          IF NOT v_cleaned_row ? v_fk_rec.fk_column THEN
            DECLARE
              v_ref_full_table text := v_fk_rec.ref_schema || '.' || v_fk_rec.ref_table;
              v_related_fk_col text;
              v_related_fk_val text;
              v_missing_fk_val text;
            BEGIN
              -- Find another FK column in payload that references same table
              FOR v_related_fk_col IN
                SELECT jsonb_object_keys(v_cleaned_row)
              LOOP
                -- Check if this column is FK to same ref table
                IF EXISTS (
                  SELECT 1
                  FROM pg_constraint c2
                  JOIN pg_attribute a2 ON a2.attrelid = c2.conrelid AND a2.attnum = ANY(c2.conkey)
                  JOIN pg_class t2 ON c2.conrelid = t2.oid
                  JOIN pg_namespace n2 ON t2.relnamespace = n2.oid
                  JOIN pg_class ct2 ON c2.confrelid = ct2.oid
                  JOIN pg_namespace cn2 ON ct2.relnamespace = cn2.oid
                  WHERE n2.nspname = v_schema
                    AND t2.relname = v_table
                    AND a2.attname = v_related_fk_col
                    AND cn2.nspname = v_fk_rec.ref_schema
                    AND ct2.relname = v_fk_rec.ref_table
                    AND c2.contype = 'f'
                ) THEN
                  -- Found related FK, lookup missing FK value
                  v_related_fk_val := v_cleaned_row->>v_related_fk_col;

                  EXECUTE format(
                    'SELECT %I::text FROM %I.%I WHERE %I = %L LIMIT 1',
                    v_fk_rec.fk_column,
                    v_fk_rec.ref_schema,
                    v_fk_rec.ref_table,
                    v_related_fk_col,
                    v_related_fk_val
                  ) INTO v_missing_fk_val;

                  IF v_missing_fk_val IS NOT NULL THEN
                    v_cleaned_row := jsonb_set(
                      v_cleaned_row,
                      ARRAY[v_fk_rec.fk_column],
                      to_jsonb(v_missing_fk_val)
                    );
                    RAISE NOTICE '  Auto-filled missing FK: % = % (from % = %)',
                      v_fk_rec.fk_column, v_missing_fk_val, v_related_fk_col, v_related_fk_val;
                    EXIT; -- Found and filled, move to next missing FK
                  END IF;
                END IF;
              END LOOP;
            EXCEPTION WHEN OTHERS THEN
              -- Ignore lookup errors
              NULL;
            END;
          END IF;
        END LOOP;

        v_transformed_payload := v_transformed_payload || jsonb_build_array(v_cleaned_row);
      END LOOP;

      v_payload := v_transformed_payload;

    v_conflict_arr := NULL;

    IF jsonb_typeof(v_op->'conflict_cols') = 'array' THEN
      SELECT array_agg(elem) INTO v_conflict_arr
      FROM jsonb_array_elements_text(v_op->'conflict_cols') AS elem;
    ELSIF COALESCE(v_op->>'conflict_cols', v_op->>'conflict_col') IS NOT NULL THEN
      v_conflict_arr := ARRAY[COALESCE(v_op->>'conflict_cols', v_op->>'conflict_col')];
    ELSE
      WITH payload_keys AS (
        SELECT DISTINCT k AS col_name
        FROM jsonb_array_elements(v_payload) AS elem
        CROSS JOIN LATERAL jsonb_each(elem) AS kv(k, v)
        WHERE jsonb_typeof(kv.v) <> 'null'
      ),
      all_unique_sets AS (
        SELECT
          i.indisprimary AS is_pk,
          array_agg(a.attname::text ORDER BY u.ord) AS cols
        FROM pg_index i
        JOIN pg_class t ON i.indrelid = t.oid
        JOIN pg_namespace n ON t.relnamespace = n.oid
        CROSS JOIN LATERAL unnest(i.indkey) WITH ORDINALITY AS u(attnum, ord)
        JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = u.attnum
        WHERE n.nspname = v_schema
          AND t.relname = v_table
          AND i.indisunique = true
          AND i.indpred IS NULL
        GROUP BY i.indisprimary, i.indexrelid
      )
      SELECT cols INTO v_conflict_arr
      FROM all_unique_sets u
      WHERE u.cols <@ COALESCE((SELECT array_agg(col_name::text) FROM payload_keys), ARRAY[]::text[])
      ORDER BY
        u.is_pk ASC,                                                      -- Non-PK first
        (array_length(u.cols, 1) = 1 AND u.cols[1] LIKE '%BanGhi') ASC,  -- Non-BanGhi first (false=0, true=1)
        array_length(u.cols, 1) ASC                                       -- Shortest first
      LIMIT 1;

      -- Debug: Log detected conflict columns
      RAISE NOTICE 'Table: %, Detected conflict columns: %', v_full_table, v_conflict_arr;
    END IF;

    IF v_conflict_arr IS NOT NULL AND array_length(v_conflict_arr, 1) > 0 THEN
      SELECT array_agg(k) INTO v_non_conflict_cols
      FROM (
        SELECT DISTINCT jsonb_object_keys(elem) AS k
        FROM jsonb_array_elements(v_payload) AS elem
      ) keys
      JOIN pg_attribute a ON a.attname = keys.k
      JOIN pg_class t ON a.attrelid = t.oid
      JOIN pg_namespace n ON t.relnamespace = n.oid
      WHERE n.nspname = v_schema
        AND t.relname = v_table
        AND a.attnum > 0
        AND NOT a.attisdropped
        AND a.attgenerated = ''
        AND NOT (keys.k = ANY(v_conflict_arr));

      SELECT
        string_agg(quote_ident(c), ', '),
        string_agg(format('rec.%1$I', c), ', '),
        string_agg(format('t.%1$I = s.%1$I', c), ' AND ')
      INTO v_conflict_targets, v_select_cols, v_join_cond
      FROM unnest(v_conflict_arr) AS c;

      v_insert_cols := v_conflict_targets;
      v_updates := NULL;

      IF v_non_conflict_cols IS NOT NULL AND array_length(v_non_conflict_cols, 1) > 0 THEN
        v_insert_cols := v_insert_cols || ', ' || (
          SELECT string_agg(quote_ident(k), ', ') FROM unnest(v_non_conflict_cols) AS k
        );
        v_select_cols := v_select_cols || ', ' || (
          SELECT string_agg(format('rec.%1$I, (elem ? %2$L) AS %3$I', k, k, '_has_' || k), ', ')
          FROM unnest(v_non_conflict_cols) AS k
        );
        v_updates := (
          SELECT string_agg(
            format('%1$I = CASE WHEN s.%2$I THEN s.%1$I ELSE t.%1$I END', k, '_has_' || k),
            ', '
          )
          FROM unnest(v_non_conflict_cols) AS k
        );
      END IF;

      -- Add audit fields to insert columns (always present via COALESCE in src CTE)
      v_insert_cols := v_insert_cols || ', "phienBanDuLieu", "cheDoChiaSe", "mucDoTiepCan", "trangThaiBanGhi", "scope", "tenantId"';

      v_sql := format(
        'WITH src AS (
           SELECT DISTINCT ON (%11$s)
             %3$s,
             COALESCE(rec."phienBanDuLieu", 1) AS "phienBanDuLieu",
             COALESCE(rec."capDoBaoVeDuLieu", ''01'') AS "capDoBaoVeDuLieu",
             COALESCE(rec."cheDoChiaSe", ''03'') AS "cheDoChiaSe",
             COALESCE(rec."mucDoTiepCan", ''02'') AS "mucDoTiepCan",
             COALESCE(rec."trangThaiBanGhi", ''02'') AS "trangThaiBanGhi",
             COALESCE(rec."scope", 0) AS "scope",
             COALESCE(rec."tenantId", 1) AS "tenantId"
           FROM jsonb_array_elements($1) AS elem
           CROSS JOIN LATERAL jsonb_populate_record(NULL::%1$I.%2$I, elem) AS rec
         ),
         old_data AS (
           SELECT to_jsonb(t.*) AS old_row, %10$s AS join_key
           FROM %1$I.%2$I t
           WHERE EXISTS (SELECT 1 FROM src s WHERE %5$s)
         ),
         upd AS (
           UPDATE %1$I.%2$I AS t
           SET %7$s
           FROM src AS s
           WHERE %5$s
           RETURNING to_jsonb(t.*) AS new_row, %10$s AS join_key
         ),
         upd_with_old AS (
           SELECT u.new_row, o.old_row, ''updated'' AS action
           FROM upd u
           LEFT JOIN old_data o USING (join_key)
         ),
         ins AS (
           INSERT INTO %1$I.%2$I (%4$s)
           SELECT %4$s FROM src s
           WHERE NOT EXISTS (SELECT 1 FROM %1$I.%2$I t WHERE %5$s)
           ON CONFLICT (%6$s) DO NOTHING
           RETURNING to_jsonb(%2$I.*) AS new_row, NULL::jsonb AS old_row, ''inserted'' AS action
         ),
         combined AS (
           SELECT new_row, old_row, action FROM upd_with_old
           UNION ALL
           SELECT new_row, old_row, action FROM ins
         ),
         changes AS (
           SELECT
             new_row,
             old_row,
             action,
             CASE
               WHEN action = ''inserted'' THEN ''{}''::jsonb
               WHEN old_row IS NULL THEN ''{}''::jsonb
               ELSE COALESCE(
                 (SELECT jsonb_object_agg(key, jsonb_build_object(''old'', old_row->key, ''new'', new_row->key))
                  FROM jsonb_each(new_row) AS kv(key, val)
                  WHERE old_row->key IS DISTINCT FROM new_row->key
                    AND key <> ALL(%9$L::text[])),
                 ''{}''::jsonb
               )
             END AS changed_fields
           FROM combined
         )
         SELECT jsonb_build_object(
           ''table'', %8$L,
           ''conflict_used'', to_jsonb(%9$L::text[]),
           ''rows'', COALESCE(jsonb_agg(
             new_row || jsonb_build_object(
               ''_action'', action,
               ''_changes'', changed_fields
             )
           ), ''[]''::jsonb)
         ) FROM changes',
        v_schema,
        v_table,
        v_select_cols,
        v_insert_cols,
        v_join_cond,
        v_conflict_targets,
        COALESCE(v_updates, 'id = t.id'),
        v_full_table,
        v_conflict_arr,
        (SELECT string_agg(format('t.%1$I', c), ' || ') FROM unnest(v_conflict_arr) AS c),
        (SELECT string_agg(format('rec.%1$I', c), ', ') FROM unnest(v_conflict_arr) AS c)
      );

    ELSE
      SELECT
        string_agg(quote_ident(keys.k), ', '),
        string_agg(format('rec.%1$I', keys.k), ', ')
      INTO v_insert_cols, v_select_cols
      FROM (
        SELECT DISTINCT jsonb_object_keys(elem) AS k
        FROM jsonb_array_elements(v_payload) AS elem
      ) keys
      JOIN pg_attribute a ON a.attname = keys.k
      JOIN pg_class t ON a.attrelid = t.oid
      JOIN pg_namespace n ON t.relnamespace = n.oid
      WHERE n.nspname = v_schema
        AND t.relname = v_table
        AND a.attnum > 0
        AND NOT a.attisdropped
        AND a.attgenerated = ''
        AND keys.k <> '_temp_id';

      -- Add audit fields to insert columns (always present via defaults)
      v_insert_cols := v_insert_cols || ', "phienBanDuLieu", "cheDoChiaSe", "mucDoTiepCan", "trangThaiBanGhi", "scope", "tenantId"';
      v_select_cols := v_select_cols || ', COALESCE(rec."phienBanDuLieu", 1), COALESCE(rec."cheDoChiaSe", ''03''), COALESCE(rec."mucDoTiepCan", ''02''), COALESCE(rec."trangThaiBanGhi", ''02''), COALESCE(rec."scope", 0), COALESCE(rec."tenantId", 1)';

      -- Check if _temp_id exists in payload
      IF EXISTS (SELECT 1 FROM jsonb_array_elements(v_payload) AS elem WHERE elem ? '_temp_id') THEN
        RAISE NOTICE '  Using _temp_id for upsert (no UNIQUE index)';

        -- Build UPDATE SET clause
        v_updates := (
          SELECT string_agg(format('%1$I = s.%1$I', k), ', ')
          FROM (SELECT DISTINCT jsonb_object_keys(elem) AS k FROM jsonb_array_elements(v_payload) AS elem) AS keys
          JOIN pg_attribute a ON a.attname = keys.k
          JOIN pg_class t ON a.attrelid = t.oid
          JOIN pg_namespace n ON t.relnamespace = n.oid
          WHERE n.nspname = v_schema AND t.relname = v_table
            AND a.attnum > 0 AND NOT a.attisdropped AND a.attgenerated = ''
            AND keys.k <> '_temp_id'
        );

        -- Fallback if no updatable columns
        IF v_updates IS NULL OR v_updates = '' THEN
          v_updates := '"_temp_id" = t."_temp_id"';
        END IF;

        -- Build SELECT columns using s.* instead of rec.*
        DECLARE
          v_select_temp text;
        BEGIN
          SELECT string_agg(format('s.%I', keys.k), ', ')
          INTO v_select_temp
          FROM (SELECT DISTINCT jsonb_object_keys(elem) AS k FROM jsonb_array_elements(v_payload) AS elem) AS keys
          JOIN pg_attribute a ON a.attname = keys.k
          JOIN pg_class t ON a.attrelid = t.oid
          JOIN pg_namespace n ON t.relnamespace = n.oid
          WHERE n.nspname = v_schema AND t.relname = v_table
            AND a.attnum > 0 AND NOT a.attisdropped AND a.attgenerated = ''
            AND keys.k <> '_temp_id';

          v_sql := format(
            'WITH src AS (
               SELECT rec.*,
                 elem->>''_temp_id'' as src_temp_id,
                 COALESCE(rec."phienBanDuLieu", 1) AS "phienBanDuLieu",
                 COALESCE(rec."cheDoChiaSe", ''03'') AS "cheDoChiaSe",
                 COALESCE(rec."mucDoTiepCan", ''02'') AS "mucDoTiepCan",
                 COALESCE(rec."trangThaiBanGhi", ''02'') AS "trangThaiBanGhi",
                 COALESCE(rec."scope", 0) AS "scope",
                 COALESCE(rec."tenantId", 1) AS "tenantId"
               FROM jsonb_array_elements($1) AS elem
               CROSS JOIN LATERAL jsonb_populate_record(NULL::%1$I.%2$I, elem) AS rec
             ),
             upd AS (
               UPDATE %1$I.%2$I AS t
               SET %3$s
               FROM src AS s
               WHERE t."_temp_id" = s.src_temp_id
               RETURNING to_jsonb(t.*) AS new_row, ''updated'' AS action
             ),
             ins AS (
               INSERT INTO %1$I.%2$I (%4$s, "_temp_id")
               SELECT %5$s, src_temp_id FROM src s
               WHERE NOT EXISTS (SELECT 1 FROM %1$I.%2$I t WHERE t."_temp_id" = s.src_temp_id)
               RETURNING to_jsonb(%2$I.*) AS new_row, ''inserted'' AS action
             ),
             combined AS (
               SELECT new_row, action FROM upd
               UNION ALL
               SELECT new_row, action FROM ins
             )
             SELECT jsonb_build_object(
               ''table'', %6$L,
               ''conflict_used'', to_jsonb(ARRAY[''_temp_id'']::text[]),
               ''rows'', COALESCE(jsonb_agg(new_row || jsonb_build_object(''_action'', action, ''_changes'', ''{}''::jsonb)), ''[]''::jsonb)
             ) FROM combined',
            v_schema,
            v_table,
            v_updates,
            v_insert_cols,
            COALESCE(v_select_temp, v_select_cols),
            v_full_table
          );
        END;
      ELSE
        -- No _temp_id, plain INSERT (old behavior)
        v_sql := format(
          'WITH ins AS (
             INSERT INTO %1$I.%2$I (%3$s)
             SELECT %4$s
             FROM jsonb_array_elements($1) AS elem
             CROSS JOIN LATERAL jsonb_populate_record(NULL::%1$I.%2$I, elem) AS rec
             RETURNING to_jsonb(%2$I.*) AS new_row
           )
           SELECT jsonb_build_object(
             ''table'', %5$L,
             ''conflict_used'', NULL,
             ''rows'', COALESCE(jsonb_agg(new_row || jsonb_build_object(''_action'', ''inserted'', ''_changes'', ''{}''::jsonb)), ''[]''::jsonb)
           ) FROM ins',
          v_schema,
          v_table,
          v_insert_cols,
          v_select_cols,
          v_full_table
        );
      END IF;
    END IF;

    -- Try batch insert first
    BEGIN
      EXECUTE v_sql INTO v_res USING v_payload;

      -- Store result for FK lookup by other tables
      INSERT INTO upsert_results (full_table_name, result_rows)
      VALUES (v_full_table, v_res->'rows')
      ON CONFLICT (full_table_name) DO UPDATE
      SET result_rows = EXCLUDED.result_rows;

      RETURN NEXT v_res;
    EXCEPTION
      WHEN foreign_key_violation OR OTHERS THEN
        -- Batch failed, try row-by-row with field removal
        RAISE WARNING 'Batch insert failed for table %, trying row-by-row: %', v_full_table, SQLERRM;

        DECLARE
          v_row jsonb;
          v_single_payload jsonb;
          v_single_res jsonb;
          v_success_rows jsonb[] := ARRAY[]::jsonb[];
          v_cleaned_count int := 0;
          v_error_field text;
          v_cleaned_row jsonb;
        BEGIN
          FOR v_row IN SELECT * FROM jsonb_array_elements(v_payload)
          LOOP
            v_cleaned_row := v_row;
            v_single_payload := jsonb_build_array(v_cleaned_row);

            -- Retry up to 10 times, removing problematic fields
            FOR i IN 1..10 LOOP
              BEGIN
                EXECUTE v_sql INTO v_single_res USING v_single_payload;

                -- Success - collect row
                IF v_single_res->'rows' IS NOT NULL THEN
                  v_success_rows := array_append(v_success_rows, (v_single_res->'rows')->0);
                END IF;
                EXIT; -- Success, exit retry loop

              EXCEPTION
                WHEN foreign_key_violation THEN
                  -- Extract field name from error message
                  -- Format: ... violates foreign key constraint "fk_TableName_fieldName"
                  v_error_field := substring(SQLERRM from 'fk_.*_(.+)"');

                  IF v_error_field IS NOT NULL THEN
                    -- Remove the problematic field and retry
                    v_cleaned_row := v_cleaned_row - v_error_field;
                    v_single_payload := jsonb_build_array(v_cleaned_row);
                    v_cleaned_count := v_cleaned_count + 1;
                    RAISE WARNING '  Removed field "%" from row (FK violation)', v_error_field;
                  ELSE
                    RAISE WARNING '  Row failed (could not parse FK field): %', SQLERRM;
                    EXIT; -- Can't fix, skip this row
                  END IF;

                WHEN OTHERS THEN
                  -- Try to extract column name from error message
                  v_error_field := substring(SQLERRM from 'column "([^"]+)"');

                  IF v_error_field IS NOT NULL THEN
                    -- Found column name - set it to NULL instead of removing
                    v_cleaned_row := jsonb_set(v_cleaned_row, ARRAY[v_error_field], 'null'::jsonb);
                    v_single_payload := jsonb_build_array(v_cleaned_row);
                    v_cleaned_count := v_cleaned_count + 1;
                    RAISE WARNING '  Set field "%" to NULL (error: %)', v_error_field, SQLERRM;
                  ELSE
                    -- Cannot identify column - type cast error without column name
                    -- Insert row with all valid fields, invalid field already removed by Rust validation
                    RAISE WARNING '  Row has type mismatch (Rust validation should have removed invalid fields): %', SQLERRM;
                    EXIT; -- Skip retry loop, let INSERT attempt with current cleaned row
                  END IF;
              END;
            END LOOP;
          END LOOP;

          -- Return aggregated result
          RETURN NEXT jsonb_build_object(
            'table', v_full_table,
            'conflict_used', to_jsonb(v_conflict_arr),
            'rows', COALESCE(to_jsonb(v_success_rows), '[]'::jsonb),
            'cleaned_fields_count', v_cleaned_count
          );
        END;
    END;
  END LOOP;
END;
$$;
