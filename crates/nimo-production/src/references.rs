//! Budgeted image generation produces candidates and a durable operation record.
use crate::ledger::Ledger;
use nimo_core::{
    Error, Project, Result,
    fs::{atomic_write, hash_bytes, safe_join, write_json},
    money::Usd,
};
use nimo_provider::{ImageRequest, ModelCaps, ModelKind, ModelProvider, staging::AssetStager};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub parent_run_id: Option<String>,
    pub shot: Option<String>,
    pub entity: String,
    pub role: String,
    pub prompt: String,
    pub sources: Vec<String>,
    pub model: Option<String>,
    pub budget: Option<Usd>,
    pub approved: bool,
    pub dry_run: bool,
    pub authorized_plan_hash: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quote {
    #[serde(default)]
    pub shot: Option<String>,
    pub destination: String,
    pub routing: Value,
    pub model: ModelCaps,
    pub entity: String,
    pub role: String,
    pub prompt: String,
    pub sources: Vec<nimo_assets::ResolvedReference>,
    pub maximum_usd: Usd,
    pub budget_usd: Option<Usd>,
    pub delivery: String,
    pub plan_hash: String,
}
pub async fn quote(
    project: &Project,
    options: &Options,
    provider: &dyn ModelProvider,
    delivery: &dyn AssetStager,
) -> Result<Quote> {
    project.ensure_valid()?;
    let config = nimo_core::config::effective(Some(project))?;
    let mut routing = json!({});
    for (key, target) in [
        ("privacy.zdr", "zdr"),
        ("privacy.data_collection", "data_collection"),
        ("providers.ignore", "ignore"),
    ] {
        if let Some(value) = config[key].get("value") {
            let valid = match target {
                "zdr" => value.is_boolean(),
                "data_collection" => matches!(value.as_str(), Some("allow" | "deny")),
                "ignore" => value.as_array().is_some_and(|items| {
                    items
                        .iter()
                        .all(|item| item.as_str().is_some_and(nimo_core::project::valid_slug))
                }),
                _ => false,
            };
            if !valid {
                return Err(Error::new(
                    2,
                    "INVALID_CONFIG_VALUE",
                    format!("Invalid {key} policy"),
                ));
            }
            routing[target] = value.clone();
        }
    }
    let entity = project.entity(&options.entity)?;
    let mut source_ids = options.sources.clone();
    let mut shot_context = String::new();
    if let Some(id) = &options.shot {
        if !["first-frame", "last-frame"].contains(&options.role.as_str()) {
            return Err(Error::new(
                2,
                "INVALID_FRAME_ROLE",
                "Shot frame generation requires first-frame or last-frame",
            ));
        }
        let (scene, shot) = project.shot(id)?;
        let resolved = nimo_assets::resolve_frame_inputs(project, scene, shot)?;
        let blockers = resolved
            .blockers
            .iter()
            .filter(|b| !(provider.fixture() && b.code == "FIXTURE_REFERENCE"))
            .collect::<Vec<_>>();
        if !blockers.is_empty() {
            return Err(Error::new(
                4,
                "BLOCKED_FRAME_INPUTS",
                "Approve the shot's visual masters before creating a composite frame",
            )
            .context(json!({"blockers":blockers})));
        }
        source_ids.extend(resolved.references.into_iter().map(|r| r.asset.id));
        shot_context = format!(
            "\nCompose a {} for shot {}.\nScene: {}\n{}\nShot: {}\n{}",
            options.role,
            id,
            scene.document.metadata.title,
            scene.document.body,
            shot.metadata.title,
            shot.body
        );
        if let Some(layout) = &resolved.spatial {
            shot_context.push_str(&layout.direction());
        }
    }
    source_ids.sort();
    source_ids.dedup();
    if !nimo_assets::valid_role(&options.role)
        || options.prompt.trim().is_empty()
        || options.prompt.len() > 16384
    {
        return Err(Error::new(
            2,
            "INVALID_REFERENCE",
            "Supply a valid role and nonempty prompt of at most 16 KiB",
        ));
    }
    let mut sources = vec![];
    for id in &source_ids {
        let (entity, asset) = nimo_assets::find(project, id)?;
        nimo_assets::verify(project, &entity, &asset)?;
        if asset.status != "approved"
            || (!provider.fixture() && asset.fixture)
            || !["original-fiction", "licensed", "consented"].contains(&asset.rights.as_str())
        {
            return Err(Error::new(
                4,
                "REFERENCE_UNAPPROVED",
                "Image generation inputs must be approved and rights-cleared; fixture inputs are confined to fixture providers",
            ));
        }
        sources.push(nimo_assets::ResolvedReference { entity, asset });
    }
    let models = if options.dry_run {
        let path = safe_join(&project.root, ".nimo/cache/models-image.json")?;
        let value: Value = serde_json::from_slice(&std::fs::read(path).map_err(|_| {
            Error::new(
                4,
                "MODEL_CATALOG_MISSING",
                "Refresh image models explicitly before an offline dry run",
            )
        })?)?;
        serde_json::from_value::<Vec<ModelCaps>>(value["models"].clone())
            .map_err(|_| Error::new(2, "INVALID_MODEL_CACHE", "Invalid image model cache"))?
    } else {
        provider.list_models(ModelKind::Image).await?
    };
    let mut candidates = vec![];
    let mut failure = Error::new(
        4,
        "IMAGE_MODEL_UNAVAILABLE",
        "No compatible image model with verified bounded pricing",
    );
    for model in models
        .into_iter()
        .filter(|m| options.model.as_ref().is_none_or(|id| id == &m.id))
    {
        let bounded = if options.dry_run {
            if !provider.fixture() && model.raw["nimo_pricing_bound"].is_null() {
                Err(Error::new(
                    6,
                    "PRICING_BOUND_UNVERIFIED",
                    "Offline image quoting needs a cached verified pricing bound",
                ))
            } else {
                Ok(model)
            }
        } else {
            provider.bounded_model(&model).await
        };
        match bounded.and_then(|m| {
            if !sources.is_empty()
                && (!delivery.supports(&m) || m.reference_limit.is_none_or(|n| n < sources.len()))
            {
                return Err(Error::new(
                    4,
                    "REFERENCE_MODE_UNSUPPORTED",
                    "Image endpoint reference capacity is unknown or insufficient",
                ));
            }
            m.quote_image_with_references(sources.len())
                .map(|cost| (cost, m))
        }) {
            Ok(candidate) => candidates.push(candidate),
            Err(error) => failure = error,
        }
    }
    candidates.sort_by(|(a, ma), (b, mb)| a.cmp(b).then(ma.id.cmp(&mb.id)));
    let (maximum, model) = candidates.into_iter().next().ok_or(failure)?;
    if options.budget.is_some_and(|cap| cap < maximum) {
        return Err(Error::new(
            6,
            "BUDGET_INSUFFICIENT",
            "Reference generation exceeds the supplied cap",
        ));
    }
    let prompt = format!(
        "Create a candidate reference for {}. Preserve established canon; no automatic approval.\n{}\nRequested reference role: {}\n{}{}",
        entity.document.metadata.title,
        entity.document.body,
        options.role,
        options.prompt,
        shot_context
    );
    if prompt.len() > 65536 {
        return Err(Error::new(
            4,
            "CONTEXT_TOO_LARGE",
            "Frame generation context exceeds 64 KiB",
        ));
    }
    let mut quote = Quote {
        shot: options.shot.clone(),
        destination: provider.endpoint(),
        routing,
        model,
        entity: options.entity.clone(),
        role: options.role.clone(),
        prompt,
        sources,
        maximum_usd: maximum,
        budget_usd: options.budget,
        delivery: delivery.description(),
        plan_hash: String::new(),
    };
    quote.plan_hash = hash_bytes(&serde_json::to_vec(&quote)?);
    Ok(quote)
}
fn persist(project: &Project, id: &str, record: &Value) -> Result<()> {
    write_json(
        &safe_join(
            &project.root,
            format!("production/reference-runs/{id}.json"),
        )?,
        record,
        true,
    )
}
pub fn runs(project: &Project) -> Result<Vec<Value>> {
    let directory = safe_join(&project.root, "production/reference-runs")?;
    let mut records = vec![];
    if directory.is_dir() {
        for entry in std::fs::read_dir(directory)? {
            let entry = entry?;
            if entry.path().extension().is_some_and(|e| e == "json") {
                let value: Value = serde_json::from_slice(&std::fs::read(safe_join(
                    &project.root,
                    std::path::Path::new("production/reference-runs").join(entry.file_name()),
                )?)?)?;
                if value["schema"] != "nimo-reference-run/0.1" {
                    return Err(Error::new(
                        2,
                        "UNSUPPORTED_SCHEMA",
                        "Unsupported reference generation record",
                    ));
                }
                records.push(value);
            }
        }
    }
    records.sort_by_key(|v| v["id"].as_str().unwrap_or("").to_owned());
    Ok(records)
}
pub async fn generate(
    project: &Project,
    options: &Options,
    provider: &dyn ModelProvider,
    delivery: &dyn AssetStager,
) -> Result<Value> {
    let quote = quote(project, options, provider, delivery).await?;
    if options.dry_run {
        return Ok(json!({"dry_run":true,"paid_jobs":0,"quote":quote}));
    }
    let cap = options.budget.ok_or_else(|| {
        Error::new(
            6,
            "BUDGET_REQUIRED",
            "Supply a positive reference-generation cap",
        )
    })?;
    if !options.approved {
        return Err(Error::new(
            6,
            "SPEND_APPROVAL_REQUIRED",
            "Explicit capped consent is required for reference generation",
        ));
    }
    if options
        .authorized_plan_hash
        .as_ref()
        .is_some_and(|expected| expected != &quote.plan_hash)
    {
        return Err(Error::new(
            7,
            "AUTHORIZED_PLAN_CHANGED",
            "Reference inputs, model, pricing or delivery changed after consent",
        ));
    }
    let mut ledger = Ledger::new(cap)?;
    let operation = ledger.reserve("reference-image", quote.maximum_usd)?;
    let mut request = ImageRequest {
        model: quote.model.id.clone(),
        prompt: quote.prompt.clone(),
        input_references: vec![],
        n: 1,
        provider: quote.routing.clone(),
    };
    for source in &quote.sources {
        nimo_assets::verify(project, &source.entity, &source.asset)?;
        let path = nimo_assets::asset_path(project, &source.entity, &source.asset)?;
        request.input_references.push(
            delivery
                .stage(&path, &source.asset.sha256, &source.asset.mime)
                .await?
                .image_part(),
        );
    }
    let id = format!("reference-{}", uuid::Uuid::new_v4());
    let _lock =
        nimo_core::fs::Lock::acquire(&safe_join(&project.root, format!(".nimo/state/{id}.lock"))?)?;
    let mut record = json!({"schema":"nimo-reference-run/0.1","id":id,"state":"submission_intent","fixture":provider.fixture(),"provider":provider.name(),"provider_endpoint":provider.endpoint(),"quote":quote,"ledger":ledger,"consent":{"cap_usd":cap,"plan_hash":quote.plan_hash,"method":"explicit-director-consent","parent_run_id":options.parent_run_id}});
    persist(project, &id, &record)?;
    let result = match provider.generate_image(&request).await {
        Ok(result) => result,
        Err(error) => {
            ledger.state(&operation, "unknown")?;
            record["ledger"] = serde_json::to_value(&ledger)?;
            record["state"] = json!(if error.code == "SUBMISSION_UNCERTAIN" {
                "submission_uncertain"
            } else {
                "failed"
            });
            record["error"] = json!(error.code);
            persist(project, &id, &record)?;
            return Err(
                error.context(json!({"reference_run_id":id,"automatic_resubmission":false}))
            );
        }
    };
    let output = safe_join(
        &project.root,
        format!(".nimo/state/reference-results/{id}.image"),
    )?;
    atomic_write(&output, &result.bytes, false)?;
    record["state"] = json!("received");
    record["result_sha256"] = json!(hash_bytes(&result.bytes));
    // Save the received artifact before interpreting billing or registering it.
    // Recovery must never purchase a replacement for bytes already received.
    persist(project, &id, &record)?;
    let actual = nimo_provider::usage_cost(&result.usage).map_err(|error| {
        error.context(json!({"reference_run_id":id,"automatic_resubmission":false}))
    })?;
    record["usage"] = json!({"cost":actual});
    let reconciled = ledger.reconcile(&operation, actual);
    record["ledger"] = serde_json::to_value(&ledger)?;
    persist(project, &id, &record)?;
    reconciled?;
    register_result(project, &mut record)
}

fn register_result(project: &Project, record: &mut Value) -> Result<Value> {
    let id = record["id"]
        .as_str()
        .ok_or_else(|| Error::new(2, "INVALID_REFERENCE_RUN", "Missing reference run ID"))?
        .to_owned();
    let quote: Quote = serde_json::from_value(record["quote"].clone())?;
    let fixture = record["fixture"]
        .as_bool()
        .ok_or_else(|| Error::new(2, "INVALID_REFERENCE_RUN", "Missing fixture provenance"))?;
    let output = safe_join(
        &project.root,
        format!(".nimo/state/reference-results/{id}.image"),
    )?;
    if !output.is_file()
        || record["result_sha256"].as_str() != Some(nimo_core::fs::hash(&output)?.as_str())
    {
        return Err(Error::new(
            4,
            "REFERENCE_RESULT_UNAVAILABLE",
            "No verified local result is available; reconcile the original request manually before any new purchase",
        ));
    }
    let entity = project.entity(&quote.entity)?;
    let existing = nimo_assets::manifest(project, &quote.entity)?
        .assets
        .into_iter()
        .find(|asset| {
            asset
                .extra
                .get("generation")
                .is_some_and(|g| g["reference_run_id"] == id)
        });
    let asset = if let Some(asset) = existing {
        nimo_assets::verify(project, &quote.entity, &asset)?;
        if asset.sha256 != record["result_sha256"].as_str().unwrap_or("")
            || asset.fixture != fixture
        {
            return Err(Error::new(
                4,
                "REFERENCE_RESULT_CHANGED",
                "Registered result differs from the original received artifact",
            ));
        }
        asset
    } else {
        nimo_assets::import_with_provenance(
            project,
            &output,
            &entity.kind,
            &quote.entity,
            &quote.role,
            "original-fiction",
            fixture,
            Some(
                json!({"reference_run_id":id,"shot_id":quote.shot,"provider":record["provider"],"model":quote.model.id,"prompt":quote.prompt,"inputs":quote.sources.iter().map(|source|json!({"entity":source.entity,"id":source.asset.id,"sha256":source.asset.sha256})).collect::<Vec<_>>()}),
            ),
        )?
    };
    record["asset"] = serde_json::to_value(asset)?;
    record["state"] = json!("completed");
    persist(project, &id, record)?;
    Ok(record.clone())
}

/// Recover candidate registration from already downloaded bytes. No provider calls.
pub fn recover(project: &Project, id: &str) -> Result<Value> {
    if !nimo_core::project::valid_slug(id) {
        return Err(Error::new(
            2,
            "INVALID_REFERENCE_RUN",
            "Invalid reference run ID",
        ));
    }
    let _lock =
        nimo_core::fs::Lock::acquire(&safe_join(&project.root, format!(".nimo/state/{id}.lock"))?)?;
    let mut record: Value = serde_json::from_slice(&std::fs::read(safe_join(
        &project.root,
        format!("production/reference-runs/{id}.json"),
    )?)?)?;
    if record["schema"] != "nimo-reference-run/0.1" || record["id"] != id {
        return Err(Error::new(
            2,
            "INVALID_REFERENCE_RUN",
            "Reference run schema or ID mismatch",
        ));
    }
    register_result(project, &mut record)
}
