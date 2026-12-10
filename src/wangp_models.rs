use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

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

pub fn checkpoint_statuses(
    models: &[Model],
    mut validate: impl FnMut(Value) -> Result<Value, String>,
) -> Result<HashMap<String, bool>, String> {
    let ids: Vec<_> = models.iter().map(|model| model.id.as_str()).collect();
    let mut batches: Vec<Vec<&str>> = ids.chunks(16).rev().map(<[&str]>::to_vec).collect();
    let mut statuses = HashMap::new();
    while let Some(batch) = batches.pop() {
        let settings: Vec<_> = batch
            .iter()
            .map(|model| json!({"model_type":model,"prompt":"Check model files."}))
            .collect();
        let report = validate(json!({"settings":settings}))?;
        let shared = &report["every_task"];
        if let Some(tasks) = report["tasks"].as_array() {
            for task in tasks {
                let model = task["model_type"]
                    .as_str()
                    .or_else(|| shared["model_type"].as_str());
                let available = task["availability"]["available"]
                    .as_bool()
                    .or_else(|| shared["availability"]["available"].as_bool());
                if let (Some(model), Some(available)) = (model, available) {
                    statuses.insert(model.to_owned(), available);
                }
            }
        }
        if batch.len() > 1 {
            let mut remaining: Vec<_> = batch
                .into_iter()
                .filter(|model| !statuses.contains_key(*model))
                .collect();
            if !remaining.is_empty() {
                let right = remaining.split_off(remaining.len().div_ceil(2));
                if !right.is_empty() {
                    batches.push(right);
                }
                batches.push(remaining);
            }
        }
    }
    Ok(statuses)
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
    fn failed_preflight_does_not_hide_other_models_or_mark_unknown_as_missing() {
        let models = ["ready", "requires_reference", "missing"].map(|id| Model {
            id: id.into(),
            name: id.into(),
            output: "image".into(),
        });
        let statuses = checkpoint_statuses(&models, |args| {
            let settings = args["settings"].as_array().unwrap();
            if settings.iter().any(|args| args["model_type"] == "requires_reference") {
                return Ok(json!({"valid":false,"tasks":[]}));
            }
            if settings[0]["model_type"] == "ready" {
                Ok(json!({"tasks":[{"model_type":"ready"}],"every_task":{"availability":{"available":true}}}))
            } else {
                Ok(json!({"tasks":[{"model_type":"missing","availability":{"available":false}}]}))
            }
        }).unwrap();
        assert_eq!(
            statuses,
            HashMap::from([("ready".into(), true), ("missing".into(), false)])
        );
    }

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
