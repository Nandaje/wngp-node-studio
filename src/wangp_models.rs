use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub output: String,
}

#[derive(Deserialize)]
pub struct ReferenceModel {
    pub category: String,
    pub family: String,
    pub name: String,
    pub description: String,
}

pub fn reference_catalog() -> Vec<ReferenceModel> {
    serde_json::from_str(include_str!("wangp_models_v20_40.json"))
        .expect("bundled WanGP model guide")
}

pub fn read_catalog(
    mut lookup: impl FnMut(Value) -> Result<Value, String>,
) -> Result<Vec<Model>, String> {
    let mut models = BTreeMap::new();
    let mut args = json!({"limit": 50});
    let mut cursors = std::collections::HashSet::new();
    loop {
        let page = lookup(args.clone())?;
        let rows = page["models"]
            .as_array()
            .ok_or("WanGP returned an invalid model list.")?;
        for row in rows {
            let Some(id) = row["model_type"].as_str() else {
                continue;
            };
            models.entry(id.to_owned()).or_insert_with(|| Model {
                id: id.into(),
                name: row["name"].as_str().unwrap_or(id).into(),
                output: row["output"].as_str().unwrap_or_default().into(),
            });
        }
        if page["has_more"] != true {
            break;
        }
        let cursor = page["next_cursor"]
            .as_str()
            .ok_or("WanGP omitted the model-list cursor.")?;
        if !cursors.insert(cursor.to_owned()) {
            return Err("WanGP repeated a model-list cursor.".into());
        }
        args["cursor"] = json!(cursor);
    }
    let mut models: Vec<_> = models.into_values().collect();
    models.sort_by_cached_key(|model| (model.name.to_lowercase(), model.id.clone()));
    Ok(models)
}

pub fn query_matches(query: &str, fields: &[&str]) -> bool {
    query.split_whitespace().all(|word| {
        fields
            .iter()
            .any(|field| field.to_lowercase().contains(word))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_guide_has_all_entries_and_lookup_paginates_exact_model_ids() {
        assert_eq!(reference_catalog().len(), 60);
        let models = read_catalog(|args| Ok(if args["cursor"].is_null() {
            json!({"models":[{"model_type":"ltx2_25_22B","name":"LTX 2.5","output":"video"}],"has_more":true,"next_cursor":"next"})
        } else {
            assert_eq!(args["cursor"], "next");
            json!({"models":[{"model_type":"z_image","name":"Z Image","output":"image"}],"has_more":false})
        })).unwrap();
        assert_eq!(
            models
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            ["ltx2_25_22B", "z_image"]
        );
        assert!(query_matches(
            "ltx video",
            &[&models[0].name, &models[0].output]
        ));
    }
}
