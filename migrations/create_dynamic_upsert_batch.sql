CREATE OR REPLACE FUNCTION public.dynamic_upsert_batch(
  p_operations jsonb
) RETURNS SETOF jsonb
LANGUAGE plpgsql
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
BEGIN
  SET CONSTRAINTS ALL DEFERRED;

  FOR v_op IN SELECT * FROM jsonb_array_elements(p_operations)
  LOOP
    v_full_table := v_op->>'table_name';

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

      v_sql := format(
        'WITH src AS (
           SELECT DISTINCT ON (%11$s) %3$s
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
        AND a.attgenerated = '';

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

    EXECUTE v_sql INTO v_res USING v_payload;
    RETURN NEXT v_res;
  END LOOP;
END;
$$;
