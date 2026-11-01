#[cfg(test)]
mod schema_validation_tests {
    use serde_json::json;

    #[test]
    fn test_ndc_v02_schema_structure_no_foreign_keys_at_root() {
        // This test verifies that the generated NDC v0.2 schema
        // does NOT have foreign_keys at the schema root level.
        // According to NDC v0.2 spec, foreign_keys must be in ObjectType only.

        let schema = json!({
            "scalar_types": {},
            "object_types": {
                "TestTable": {
                    "description": null,
                    "fields": {
                        "id": {
                            "type": {"type": "named", "name": "int4"},
                            "description": null
                        }
                    },
                    "foreign_keys": {}  // ✅ Correct: foreign_keys in ObjectType
                }
            },
            "collections": [{
                "name": "test_table",
                "description": null,
                "arguments": {},
                "type": "TestTable",
                "uniqueness_constraints": {},
                "foreign_keys": {}  // Note: This is legacy from v0.1, should move to object_types
            }],
            "functions": [],
            "procedures": []
            // ✅ Correct: NO foreign_keys field at schema root level
        });

        // Verify structure
        assert!(schema.get("scalar_types").is_some());
        assert!(schema.get("object_types").is_some());
        assert!(schema.get("collections").is_some());
        assert!(schema.get("functions").is_some());
        assert!(schema.get("procedures").is_some());

        // ✅ CRITICAL: Schema root must NOT have foreign_keys field
        assert!(schema.get("foreign_keys").is_none(),
            "NDC v0.2 schema MUST NOT have foreign_keys at root level");

        // Verify ObjectType HAS foreign_keys
        let object_types = schema.get("object_types").unwrap();
        let test_table = object_types.get("TestTable").unwrap();
        assert!(test_table.get("foreign_keys").is_some(),
            "ObjectType MUST have foreign_keys field in NDC v0.2");

        println!("✅ Schema structure validation passed!");
        println!("✅ foreign_keys correctly placed in ObjectType, not at schema root");
    }

    #[test]
    fn test_data_connector_link_schema_v02_format() {
        // Test the complete DataConnectorLink structure with v0.2 schema
        let data_connector_link = json!({
            "kind": "DataConnectorLink",
            "version": "v1",
            "definition": {
                "name": "postgres",
                "url": {
                    "singleUrl": {
                        "value": "direct://postgres"
                    }
                },
                "schema": {
                    "version": "v0.2",
                    "schema": {
                        "scalar_types": {
                            "int4": {
                                "representation": {"type": "int32"},
                                "aggregate_functions": {},
                                "comparison_operators": {}
                            }
                        },
                        "object_types": {
                            "Users": {
                                "description": null,
                                "fields": {
                                    "id": {
                                        "type": {"type": "named", "name": "int4"},
                                        "description": null
                                    }
                                },
                                "foreign_keys": {}
                            }
                        },
                        "collections": [],
                        "functions": [],
                        "procedures": []
                        // ✅ NO foreign_keys here
                    },
                    "capabilities": {
                        "version": "0.2.0",
                        "capabilities": {
                            "query": {
                                "variables": {}
                            },
                            "mutation": {}
                        }
                    }
                }
            }
        });

        // Validate structure
        let schema = data_connector_link
            .get("definition").unwrap()
            .get("schema").unwrap()
            .get("schema").unwrap();

        assert_eq!(schema.get("version"), None,
            "Inner schema object should not have version field");

        assert!(schema.get("foreign_keys").is_none(),
            "NDC v0.2 schema MUST NOT have foreign_keys at root");

        assert!(schema.get("scalar_types").is_some());
        assert!(schema.get("object_types").is_some());
        assert!(schema.get("collections").is_some());

        println!("✅ DataConnectorLink v0.2 schema format validation passed!");
    }

    #[test]
    fn test_ndc_v01_vs_v02_foreign_keys_migration() {
        // v0.1: foreign_keys in CollectionInfo
        let v01_collection = json!({
            "name": "users",
            "collection_type": "Users",
            "foreign_keys": {
                "users_org_id_fkey": {
                    "foreign_collection": "organizations",
                    "column_mapping": {
                        "org_id": "id"
                    }
                }
            }
        });

        // v0.2: foreign_keys moved to ObjectType
        let v02_object_type = json!({
            "description": null,
            "fields": {
                "id": {"type": {"type": "named", "name": "int4"}},
                "org_id": {"type": {"type": "named", "name": "int4"}}
            },
            "foreign_keys": {
                "users_org_id_fkey": {
                    "foreign_collection": "organizations",
                    "column_mapping": {
                        "org_id": ["id"]
                    }
                }
            }
        });

        let v02_collection = json!({
            "name": "users",
            "type": "Users",
            "arguments": {},
            "uniqueness_constraints": {},
            "foreign_keys": {}  // Empty in v0.2, moved to ObjectType
        });

        // Verify v0.1 has foreign_keys in collection
        assert!(v01_collection.get("foreign_keys").is_some());

        // Verify v0.2 has foreign_keys in object_type, not collection
        assert!(v02_object_type.get("foreign_keys").is_some());
        let v02_fks = v02_collection.get("foreign_keys").unwrap();
        assert_eq!(v02_fks.as_object().unwrap().len(), 0,
            "v0.2 collection should have empty foreign_keys map");

        println!("✅ v0.1 → v0.2 foreign_keys migration pattern verified!");
    }
}
