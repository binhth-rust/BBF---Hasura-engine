// Simplified group by response processing
// NDC returns flat rows with: dimension fields (e.g. "full_name") and aggregate fields (e.g. "_count")
// We need to restructure to: { keys: { fullName: "..." }, aggregates: { _count: N } }

use indexmap::IndexMap;
use lang_graphql::ast::common as ast;
use ndc_models;
use serde_json as json;

// Helper: convert snake_case to camelCase
fn snake_to_camel(s: &str) -> String {
    s.split('_')
        .enumerate()
        .map(|(i, part)| {
            if i == 0 {
                part.to_string()
            } else {
                let mut chars = part.chars();
                match chars.next() {
                    None => String::new(),
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                }
            }
        })
        .collect()
}

pub fn process_group_by_response_simple(
    rows: Option<Vec<IndexMap<ndc_models::FieldName, ndc_models::RowFieldValue>>>,
) -> Result<json::Value, String> {
    let rows = rows.unwrap_or_default();
    let mut result = Vec::new();

    for row in rows {
        let mut keys_obj = IndexMap::new();
        let mut aggregates_obj = IndexMap::new();

        for (field_name, field_value) in row {
            let field_str = field_name.as_str();

            if field_str.starts_with('_') {
                // Aggregate field (e.g. "_count")
                let alias = ast::Alias(ast::Name::new(field_str).map_err(|e| e.0)?);
                aggregates_obj.insert(alias, field_value.0);
            } else {
                // Dimension/key field (e.g. "full_name" -> "fullName")
                let camel_name = snake_to_camel(field_str);
                let alias = ast::Alias(ast::Name::new(&camel_name).map_err(|e| e.0)?);
                keys_obj.insert(alias, field_value.0);
            }
        }

        // Build result object
        let mut group_result = IndexMap::new();

        if !keys_obj.is_empty() {
            let keys_alias = ast::Alias(ast::Name::new("keys").unwrap());
            group_result.insert(keys_alias, json::to_value(keys_obj).unwrap());
        }

        if !aggregates_obj.is_empty() {
            let agg_alias = ast::Alias(ast::Name::new("aggregates").unwrap());
            group_result.insert(agg_alias, json::to_value(aggregates_obj).unwrap());
        }

        result.push(group_result);
    }

    json::to_value(result).map_err(|e| e.to_string())
}
