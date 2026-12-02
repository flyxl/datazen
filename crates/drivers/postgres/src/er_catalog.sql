-- All facts come from one PostgreSQL statement (one consistent snapshot).
-- Exact bound physical names select OIDs; neither search_path nor a parsed
-- "schema.table" spelling participates. A table is eligible only when the
-- caller can read it as a table, not via selected per-column grants.
WITH chosen AS MATERIALIZED (
    SELECT c.oid, c.relname::text AS tab
    FROM pg_catalog.pg_class AS c
    JOIN pg_catalog.pg_namespace AS ns ON ns.oid = c.relnamespace
    WHERE pg_catalog.current_database()::text COLLATE pg_catalog."C" = $1
      AND ns.nspname::text COLLATE pg_catalog."C" = $2
      AND c.relname::text COLLATE pg_catalog."C" = ANY($3::text[])
      AND c.relkind IN ('r', 'p')
      AND pg_catalog.left(ns.nspname, 3) <> 'pg_'
      AND ns.nspname <> 'information_schema'
      AND pg_catalog.has_schema_privilege(ns.oid, 'USAGE')
      AND pg_catalog.has_table_privilege(c.oid, 'SELECT')
), facts AS (
    -- One explicit namespace witness, even for an empty requested manifest.
    SELECT ''::text AS tab, -1 AS kind, 0::bigint AS constraint_oid, 0::bigint AS part,
           ''::text AS col, NULL::text AS data_type, NULL::boolean AS nullable,
           NULL::text AS target_schema, NULL::text AS target_table, NULL::text AS target_col
    FROM pg_catalog.pg_namespace AS owner_ns
    WHERE pg_catalog.current_database()::text COLLATE pg_catalog."C" = $1
      AND owner_ns.nspname::text COLLATE pg_catalog."C" = $2
      AND pg_catalog.left(owner_ns.nspname, 3) <> 'pg_'
      AND owner_ns.nspname <> 'information_schema'
      AND pg_catalog.has_schema_privilege(owner_ns.oid, 'USAGE')
    UNION ALL
    SELECT s.tab, 0 AS kind, 0::bigint AS constraint_oid, a.attnum::bigint AS part,
           a.attname::text AS col,
           pg_catalog.format_type(a.atttypid, a.atttypmod) AS data_type,
           NOT (a.attnotnull OR (ty.typtype = 'd' AND ty.typnotnull)) AS nullable,
           NULL::text AS target_schema, NULL::text AS target_table, NULL::text AS target_col
    FROM chosen AS s
    JOIN pg_catalog.pg_attribute AS a ON a.attrelid = s.oid AND a.attnum > 0 AND NOT a.attisdropped
    JOIN pg_catalog.pg_type AS ty ON ty.oid = a.atttypid
    UNION ALL
    SELECT s.tab, 1, pk.oid::bigint, u.part, a.attname::text,
           NULL::text, NULL::boolean, NULL::text, NULL::text, NULL::text
    FROM chosen AS s
    JOIN pg_catalog.pg_constraint AS pk ON pk.conrelid = s.oid AND pk.contype = 'p'
    CROSS JOIN LATERAL pg_catalog.unnest(pk.conkey) WITH ORDINALITY AS u(attnum, part)
    JOIN pg_catalog.pg_attribute AS a ON a.attrelid = s.oid AND a.attnum = u.attnum AND NOT a.attisdropped
    UNION ALL
    -- Partition-generated clones are not distinct declared foreign keys.
    -- The parent's own constraint or a distinct locally declared leaf FK is
    -- included. An invisible target never leaks its schema or relation name.
    SELECT s.tab, 2, fk.oid::bigint, l.part, src.attname::text,
           NULL::text, NULL::boolean, dst_ns.nspname::text, dst.relname::text, dst_att.attname::text
    FROM chosen AS s
    JOIN pg_catalog.pg_constraint AS fk ON fk.conrelid = s.oid
        AND fk.contype = 'f' AND fk.conparentid = 0
    JOIN pg_catalog.pg_class AS dst ON dst.oid = fk.confrelid AND dst.relkind IN ('r', 'p')
    JOIN pg_catalog.pg_namespace AS dst_ns ON dst_ns.oid = dst.relnamespace
        AND pg_catalog.left(dst_ns.nspname, 3) <> 'pg_' AND dst_ns.nspname <> 'information_schema'
        AND pg_catalog.has_schema_privilege(dst_ns.oid, 'USAGE')
        AND pg_catalog.has_table_privilege(dst.oid, 'SELECT')
    CROSS JOIN LATERAL pg_catalog.unnest(fk.conkey) WITH ORDINALITY AS l(attnum, part)
    JOIN LATERAL pg_catalog.unnest(fk.confkey) WITH ORDINALITY AS r(attnum, part) ON r.part = l.part
    JOIN pg_catalog.pg_attribute AS src ON src.attrelid = s.oid AND src.attnum = l.attnum AND NOT src.attisdropped
    JOIN pg_catalog.pg_attribute AS dst_att ON dst_att.attrelid = dst.oid
        AND dst_att.attnum = r.attnum AND NOT dst_att.attisdropped
)
SELECT tab, kind, constraint_oid, part, col, data_type, nullable, target_schema, target_table, target_col
FROM facts
ORDER BY tab COLLATE pg_catalog."C", kind, constraint_oid, part
