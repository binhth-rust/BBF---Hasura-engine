/// Snapshot tables relationship generation
///
/// Logic:
/// - Each base table (e.g. DLC_CaNhan) may have a snapshot table (DLC_CaNhan_Snapshot)
/// - Snapshot tables mirror base table structure but are NOT in flex_models
/// - For each FK relationship of base table, snapshot table gets 2x virtual relationships:
///   1. Snapshot → Snapshot of target (DLC_CaNhan_Snapshot → DM_TinhThanh_Snapshot)
///   2. Snapshot → Original target (DLC_CaNhan_Snapshot → DM_TinhThanh)
///
/// Base tables do NOT get reverse relationships to snapshot tables (Base → Snapshot excluded)
///
/// These are "virtual" relationships declared in Hasura metadata without physical FK constraints.

use std::collections::{HashMap, HashSet};
use super::introspect::ForeignKeyRelationship;

/// Augment FK relationships with snapshot table virtual relationships
///
/// For each FK in base tables:
/// - If from_table has snapshot (from_table_Snapshot exists in DB)
/// - Create 2 virtual FKs for snapshot table:
///   1. from_table_Snapshot → to_table_Snapshot (if target snapshot exists)
///   2. from_table_Snapshot → to_table (always, points to live data)
pub fn augment_with_snapshot_relationships(
    base_fks: Vec<ForeignKeyRelationship>,
    all_table_names: &[String],
) -> Vec<ForeignKeyRelationship> {
    let mut result = base_fks.clone();

    // Build set of all tables including snapshots for fast lookup
    let table_set: HashSet<String> = all_table_names.iter().cloned().collect();

    tracing::info!("🔍 Augmenting relationships with snapshot table virtual FKs...");
    tracing::info!("   Total tables in DB: {}", all_table_names.len());
    tracing::info!("   Sample table names: {:?}", all_table_names.iter().take(5).collect::<Vec<_>>());

    let mut snapshot_rels_added = 0;

    for base_fk in &base_fks {
        // Check if from_table has a snapshot version
        let snapshot_from = format!("{}_Snapshot", base_fk.from_table);

        if !table_set.contains(&snapshot_from) {
            continue; // No snapshot for this table
        }

        // 1. Virtual FK: Snapshot → Snapshot of target (always create, assume target exists)
        let snapshot_to = format!("{}_Snapshot", base_fk.to_table);
        result.push(ForeignKeyRelationship {
            from_table: snapshot_from.clone(),
            from_column: base_fk.from_column.clone(),
            to_table: snapshot_to.clone(),
            to_column: base_fk.to_column.clone(),
            constraint_name: format!("{}_snapshot_to_snapshot", base_fk.constraint_name),
        });
        snapshot_rels_added += 1;

        tracing::info!(
            "   ✓ Snapshot→Snapshot: {} ({}) → {} ({})",
            snapshot_from, base_fk.from_column, snapshot_to, base_fk.to_column
        );

        // 2. Virtual FK: Snapshot → Base (always, points to live data)
        result.push(ForeignKeyRelationship {
            from_table: snapshot_from.clone(),
            from_column: base_fk.from_column.clone(),
            to_table: base_fk.to_table.clone(),
            to_column: base_fk.to_column.clone(),
            constraint_name: format!("{}_snapshot_to_base", base_fk.constraint_name),
        });
        snapshot_rels_added += 1;

        tracing::info!(
            "   ✓ Snapshot→Base: {} ({}) → {} ({})",
            snapshot_from, base_fk.from_column, base_fk.to_table, base_fk.to_column
        );

        // 3. Virtual FK: SourceBase → SourceSnapshot (self-reference for source table)
        // Source base table → Source snapshot table (for symmetric pair)
        // e.g., DLC_BenPha → DLC_BenPha_Snapshot
        result.push(ForeignKeyRelationship {
            from_table: base_fk.from_table.clone(),
            from_column: base_fk.from_column.clone(),
            to_table: snapshot_from.clone(),
            to_column: base_fk.from_column.clone(),
            constraint_name: format!("{}_source_base_to_snapshot", base_fk.constraint_name),
        });
        snapshot_rels_added += 1;

        tracing::info!(
            "   ✓ SourceBase→SourceSnapshot: {} ({}) → {} ({})",
            base_fk.from_table, base_fk.from_column, snapshot_from, base_fk.from_column
        );

        // 4. Virtual FK: TargetBase → TargetSnapshot (self-reference for target table)
        // Target base table → Target snapshot table (for symmetric pair)
        // e.g., DM_PhuongXa → DM_PhuongXa_Snapshot
        let target_snapshot = format!("{}_Snapshot", base_fk.to_table);
        if table_set.contains(&target_snapshot) {
            result.push(ForeignKeyRelationship {
                from_table: base_fk.to_table.clone(),
                from_column: base_fk.to_column.clone(),
                to_table: target_snapshot.clone(),
                to_column: base_fk.to_column.clone(),
                constraint_name: format!("{}_target_base_to_snapshot", base_fk.constraint_name),
            });
            snapshot_rels_added += 1;

            tracing::info!(
                "   ✓ TargetBase→TargetSnapshot: {} ({}) → {} ({})",
                base_fk.to_table, base_fk.to_column, target_snapshot, base_fk.to_column
            );
        }
    }

    tracing::info!(
        "✅ Snapshot augmentation complete: {} base FKs → {} total FKs ({} virtual added)",
        base_fks.len(),
        result.len(),
        snapshot_rels_added
    );

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_snapshot_relationships_x2_multiplier() {
        // Setup: Base table with 1 FK
        let base_fks = vec![
            ForeignKeyRelationship {
                from_table: "DLC_CaNhan".to_string(),
                from_column: "tinh_thanh_id".to_string(),
                to_table: "DM_TinhThanh".to_string(),
                to_column: "id".to_string(),
                constraint_name: "fk_ca_nhan_tinh_thanh".to_string(),
            },
        ];

        // Tables: base + both snapshots exist
        let all_tables = vec![
            "DLC_CaNhan".to_string(),
            "DLC_CaNhan_Snapshot".to_string(),
            "DM_TinhThanh".to_string(),
            "DM_TinhThanh_Snapshot".to_string(),
        ];

        let result = augment_with_snapshot_relationships(base_fks, &all_tables);

        // Expect: 1 base FK + 2 virtual FKs for snapshot = 3 total
        assert_eq!(result.len(), 3);

        // Verify snapshot → snapshot
        assert!(result.iter().any(|fk|
            fk.from_table == "DLC_CaNhan_Snapshot" &&
            fk.to_table == "DM_TinhThanh_Snapshot"
        ));

        // Verify snapshot → base
        assert!(result.iter().any(|fk|
            fk.from_table == "DLC_CaNhan_Snapshot" &&
            fk.to_table == "DM_TinhThanh"
        ));
    }

    #[test]
    fn test_snapshot_only_target_has_snapshot() {
        let base_fks = vec![
            ForeignKeyRelationship {
                from_table: "TableA".to_string(),
                from_column: "b_id".to_string(),
                to_table: "TableB".to_string(),
                to_column: "id".to_string(),
                constraint_name: "fk_a_b".to_string(),
            },
        ];

        // Only from_table has snapshot, target does not
        let all_tables = vec![
            "TableA".to_string(),
            "TableA_Snapshot".to_string(),
            "TableB".to_string(),
            // NO TableB_Snapshot
        ];

        let result = augment_with_snapshot_relationships(base_fks, &all_tables);

        // Expect: 1 base + 1 virtual (snapshot → base only, no snapshot → snapshot)
        assert_eq!(result.len(), 2);

        assert!(result.iter().any(|fk|
            fk.from_table == "TableA_Snapshot" &&
            fk.to_table == "TableB"
        ));

        // Should NOT have snapshot → snapshot since target snapshot missing
        assert!(!result.iter().any(|fk|
            fk.to_table == "TableB_Snapshot"
        ));
    }

    #[test]
    fn test_no_snapshot_tables() {
        let base_fks = vec![
            ForeignKeyRelationship {
                from_table: "TableX".to_string(),
                from_column: "y_id".to_string(),
                to_table: "TableY".to_string(),
                to_column: "id".to_string(),
                constraint_name: "fk_x_y".to_string(),
            },
        ];

        // No snapshot tables at all
        let all_tables = vec![
            "TableX".to_string(),
            "TableY".to_string(),
        ];

        let result = augment_with_snapshot_relationships(base_fks, &all_tables);

        // Should return base FKs unchanged
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].from_table, "TableX");
    }
}
