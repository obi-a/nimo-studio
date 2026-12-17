//! Read-only spatial review for new or already selected takes.
use nimo_assets::ResolvedReference;
use nimo_core::{
    Error, Project, Result,
    fs::hash,
    media,
    spatial::{self, ShotLayout},
};
use nimo_media::Ffmpeg;
use serde_json::{Value, json};
use std::path::Path;

pub(crate) fn check(
    project: &Project,
    engine: &Ffmpeg,
    layout: &ShotLayout,
    refs: &[ResolvedReference],
    path: &Path,
    duration: f64,
) -> Value {
    if layout.view.points.is_empty() {
        return json!({"status":"manual_review","requires_review":true});
    }
    let measure = || -> Result<Value> {
        let pin = layout
            .view
            .references
            .first()
            .ok_or_else(|| Error::new(2, "SPATIAL_REFERENCE_MISSING", "Missing view master"))?;
        let master = refs
            .iter()
            .find(|r| {
                r.entity == pin.entity && r.asset.role == pin.role && r.asset.id == pin.asset_id
            })
            .ok_or_else(|| {
                Error::new(4, "SPATIAL_REFERENCE_MISSING", "Pinned master unavailable")
            })?;
        nimo_assets::verify(project, &master.entity, &master.asset)?;
        let image = nimo_assets::asset_path(project, &master.entity, &master.asset)?;
        let mut report = engine.check_spatial(path, duration, &image, &layout.view)?;
        report["reference"] = json!({"id":pin.asset_id,"sha256":master.asset.sha256});
        Ok(report)
    };
    // A failed measurement must not turn an acknowledged take into a paid retry.
    measure()
        .unwrap_or_else(|e| json!({"status":"uncertain","reason":e.code,"requires_review":true}))
}

pub fn inspect(
    project: &Project,
    id: &str,
    only: Option<&str>,
    measure: bool,
    engine: &Ffmpeg,
) -> Result<Value> {
    project.ensure_valid()?;
    let scene = project.scene(id)?;
    if let Some(shot) = only
        && !scene.shots.iter().any(|s| s.metadata.id == shot)
    {
        return Err(Error::new(3, "SHOT_NOT_FOUND", "Shot is not in this scene"));
    }
    let selections = media::selections(project, scene)?;
    let mut reports = vec![];
    for shot in &scene.shots {
        let key = &shot.metadata.id;
        if only.is_some_and(|s| s != key) {
            continue;
        }
        let Some(layout) = spatial::resolve(project, scene, &shot.metadata)? else {
            reports.push(json!({"shot_id":key,"status":"not_configured"}));
            continue;
        };
        let inputs = nimo_assets::resolve_frame_inputs(project, scene, shot)?;
        let pins: Vec<_> = inputs
            .references
            .iter()
            .filter(|r| {
                layout
                    .view
                    .references
                    .iter()
                    .any(|p| p.asset_id == r.asset.id && p.entity == r.entity)
            })
            .map(|r| json!({"id":r.asset.id,"sha256":r.asset.sha256}))
            .collect();
        let mut item = json!({"shot_id":key,"spatial":layout,"references":pins,"blockers":inputs.blockers,"status":"configured"});
        if !inputs.blockers.is_empty() {
            item["status"] = json!("blocked");
        } else if measure {
            if let Some(sel) = selections.selections.get(key) {
                let take = media::take(project, scene, &sel.take_id)?;
                let path = nimo_core::storage::resolve(project, &take.path)?;
                item["take_id"] = json!(sel.take_id);
                item["fixture"] = json!(take.fixture);
                item["sha256"] = json!(take.sha256);
                item["layout_matches_production"] =
                    json!(take.provenance["spatial"] == item["spatial"]);
                if take.shot_id != *key || !path.is_file() || hash(&path)? != take.sha256 {
                    item["status"] = json!("missing_or_changed_take");
                } else {
                    let duration = take.provenance["editorial_duration"]
                        .as_f64()
                        .unwrap_or(shot.metadata.duration_seconds);
                    let evidence = check(
                        project,
                        engine,
                        &layout,
                        &inputs.references,
                        &path,
                        duration,
                    );
                    item["status"] = evidence["status"].clone();
                    item["evidence"] = evidence;
                }
            } else {
                item["status"] = json!("no_selected_take");
            }
        }
        reports.push(item);
    }
    Ok(
        json!({"scene_id":id,"checked_selected_takes":measure,"shots":reports,"paid_jobs":0,"director_review_required":true}),
    )
}
