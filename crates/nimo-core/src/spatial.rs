//! Location-owned set geometry. Only the effective view travels with a shot.
use crate::{Error, Project, Result, Scene, ShotMeta, fs::safe_join, valid_slug};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub schema: String,
    pub location_id: String,
    pub anchors: BTreeMap<String, String>,
    #[serde(default)]
    pub placements: BTreeMap<String, String>,
    #[serde(default)]
    pub constraints: Vec<String>,
    pub default_view: String,
    pub views: BTreeMap<String, View>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub direction: String,
    #[serde(default)]
    pub references: Vec<Pin>,
    /// Landmarks on the first pinned reference, in fractions of its width and height.
    #[serde(default)]
    pub points: BTreeMap<String, [f64; 2]>,
    #[serde(default = "default_tolerance")]
    pub tolerance: f64,
}
fn default_tolerance() -> f64 {
    0.05
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub entity: String,
    pub role: String,
    pub asset_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ShotLayout {
    pub location_id: String,
    pub anchors: BTreeMap<String, String>,
    pub placements: BTreeMap<String, String>,
    pub constraints: Vec<String>,
    pub view_id: String,
    pub view: View,
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(2, "INVALID_SPATIAL_LAYOUT", message)
}
fn text(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 1024
}

pub(crate) fn load(project: &Project, dir: &Path, id: &str) -> Result<Option<Layout>> {
    let file = safe_join(&project.root, dir.join("spatial.yaml"))?;
    if !file.try_exists()? {
        return Ok(None);
    }
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > 65536 {
        return Err(invalid("Expected a spatial.yaml file of at most 64 KiB"));
    }
    let layout: Layout =
        serde_saphyr::from_str(&fs::read_to_string(file)?).map_err(|e| invalid(e.to_string()))?;
    if layout.schema != "nimo-spatial/0.1"
        || layout.location_id != id
        || layout.anchors.is_empty()
        || layout.anchors.len() > 64
        || layout
            .anchors
            .iter()
            .any(|(key, value)| !valid_slug(key) || !text(value))
        || layout.constraints.iter().any(|s| !text(s))
        || !layout.views.contains_key(&layout.default_view)
    {
        return Err(invalid(format!(
            "{id} needs a matching schema and location, fixed anchors and a known default view"
        )));
    }
    for (character, anchor) in &layout.placements {
        if !project
            .entity(character)
            .is_ok_and(|e| e.kind == "character")
            || !layout.anchors.contains_key(anchor)
        {
            return Err(invalid(format!(
                "Unknown character or anchor in placement {character} at {anchor}"
            )));
        }
    }
    for (key, view) in &layout.views {
        if !valid_slug(key)
            || !text(&view.direction)
            || !view.tolerance.is_finite()
            || view.tolerance <= 0.0
            || view.tolerance > 0.25
        {
            return Err(invalid(format!(
                "Invalid view name, direction or tolerance for {key}"
            )));
        }
        let mut roles = BTreeSet::new();
        for pin in &view.references {
            let scoped = match pin.role.as_str() {
                "location-master" => pin.entity == id,
                "vehicle-exterior" | "cockpit-interior" => project
                    .entity(&pin.entity)
                    .is_ok_and(|e| e.kind == "vehicle"),
                "style-guide" => {
                    pin.entity == id
                        || project
                            .entity(&pin.entity)
                            .is_ok_and(|e| e.kind == "vehicle")
                }
                _ => false,
            };
            if !scoped || !valid_slug(&pin.asset_id) || !roles.insert((&pin.entity, &pin.role)) {
                return Err(invalid(format!(
                    "Invalid or duplicate set reference {} for {key}",
                    pin.asset_id
                )));
            }
        }
        if !view.points.is_empty() {
            if view.references.is_empty() || !(2..=8).contains(&view.points.len()) {
                return Err(invalid(format!(
                    "{key} requires a pinned reference and 2–8 points"
                )));
            }
            for (name, point) in &view.points {
                if !layout.anchors.contains_key(name)
                    || point.iter().any(|v| !(0.0..=1.0).contains(v))
                    || view
                        .points
                        .iter()
                        .any(|(other, p)| other != name && p == point)
                {
                    return Err(invalid(format!(
                        "Invalid, coincident or unknown point {name} for {key}"
                    )));
                }
            }
        }
    }
    Ok(Some(layout))
}

/// Explicit views fail closed. Locations without a layout retain legacy behavior.
pub fn resolve_view<'a>(
    project: &'a Project,
    location: Option<&str>,
    requested: Option<&str>,
    vehicles: &[String],
) -> Result<Option<(&'a Layout, &'a str)>> {
    let layout = location
        .map(|id| project.entity(id))
        .transpose()?
        .and_then(|e| e.spatial.as_ref());
    let Some(layout) = layout else {
        if requested.is_some() {
            return Err(invalid(
                "A spatial_view requires a layout at the effective location",
            ));
        }
        return Ok(None);
    };
    let key = requested.unwrap_or(&layout.default_view);
    let (id, view) = layout.views.get_key_value(key).ok_or_else(|| {
        invalid(format!(
            "Unknown camera view {key} at {}",
            layout.location_id
        ))
    })?;
    if view
        .references
        .iter()
        .any(|pin| pin.entity != layout.location_id && !vehicles.contains(&pin.entity))
    {
        return Err(invalid(format!(
            "View {key} references a vehicle outside this shot"
        )));
    }
    Ok(Some((layout, id)))
}

impl View {
    pub fn validate_pins(&self, needs: &[crate::ReferenceNeed]) -> Result<()> {
        for pin in &self.references {
            if needs.iter().any(|need| {
                need.entity == pin.entity
                    && need.role == pin.role
                    && need
                        .asset_id
                        .as_ref()
                        .is_some_and(|asset| *asset != pin.asset_id)
            }) {
                return Err(invalid(format!(
                    "Shot conflicts with the camera's pinned {} {}",
                    pin.role, pin.asset_id
                )));
            }
        }
        Ok(())
    }
}

pub fn resolve(project: &Project, scene: &Scene, shot: &ShotMeta) -> Result<Option<ShotLayout>> {
    let location = shot
        .location
        .as_deref()
        .or(scene.document.metadata.location.as_deref());
    let Some((layout, id)) = resolve_view(
        project,
        location,
        shot.spatial_view.as_deref(),
        &shot.vehicles,
    )?
    else {
        return Ok(None);
    };
    let view = &layout.views[id];
    view.validate_pins(&shot.reference_requirements)?;
    Ok(Some(ShotLayout {
        location_id: layout.location_id.clone(),
        anchors: layout.anchors.clone(),
        placements: layout
            .placements
            .iter()
            .filter(|(id, _)| shot.characters.contains(id))
            .map(|(id, pos)| (id.clone(), pos.clone()))
            .collect(),
        constraints: layout.constraints.clone(),
        view_id: id.into(),
        view: view.clone(),
    }))
}

impl ShotLayout {
    pub fn direction(&self) -> String {
        let mut text = format!(
            "\nSpatial continuity for {}. Camera view {}. {}\nPreserve the size, separation and orientation of these fixed landmarks throughout the shot. Only the listed cast may appear.\n",
            self.location_id, self.view_id, self.view.direction
        );
        for (key, description) in &self.anchors {
            text.push_str(&format!("Fixed {key}: {description}\n"));
        }
        for (actor, anchor) in &self.placements {
            text.push_str(&format!("Keep {actor} at {anchor}.\n"));
        }
        for rule in &self.constraints {
            text.push_str(rule);
            text.push('\n');
        }
        for (anchor, [x, y]) in &self.view.points {
            text.push_str(&format!("Keep {anchor} near ({x}, {y}) in frame coordinates from top left to bottom right, scaled from 0 to 1.\n"));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const LAYOUT: &str = r#"
schema: nimo-spatial/0.1
location_id: office
anchors:
  desk: Center desk
  shelf: Back wall
placements: {ada: desk, bo: shelf}
constraints: [Keep the desk parallel to the shelf]
default_view: wide
views:
  wide:
    direction: Locked across the desk
    references: [{entity: office, role: location-master, asset_id: office-wide-v001}]
    points: {desk: [0.3, 0.7], shelf: [0.7, 0.3]}
  reverse:
    direction: Over the desk toward the door
"#;
    fn office() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("film");
        crate::scaffold::create("Film", "demo", Some(&root), false, false).unwrap();
        let dir = root.join("locations/office");
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("location.md"),
            "---\nid: office\ntitle: Office\n---\nUnchanged.\n",
        )
        .unwrap();
        fs::write(dir.join("spatial.yaml"), LAYOUT).unwrap();
        t
    }

    #[test]
    fn reuse_across_scenes_respects_inheritance_view_and_cast() {
        let t = office();
        let project = Project::load(&t.path().join("film")).unwrap();
        project.ensure_valid().unwrap();
        for mut scene in project.scenes.clone() {
            let mut shot = scene.shots[0].metadata.clone();
            assert!(resolve(&project, &scene, &shot).unwrap().is_none());
            scene.document.metadata.location = Some("office".into());
            shot.location = None;
            shot.characters = vec!["ada".into()];
            let wide = resolve(&project, &scene, &shot).unwrap().unwrap();
            assert_eq!(wide.view_id, "wide");
            assert!(wide.direction().contains("Keep ada at desk"));
            assert!(!wide.direction().contains("bo at shelf"));
            shot.spatial_view = Some("reverse".into());
            let single = resolve(&project, &scene, &shot).unwrap().unwrap();
            assert_eq!(single.view_id, "reverse");
            assert!(single.view.points.is_empty());
            shot.location = Some("harbor".into());
            assert!(resolve(&project, &scene, &shot).is_err());
            shot.spatial_view = None;
            assert!(resolve(&project, &scene, &shot).unwrap().is_none());
        }
    }

    #[test]
    fn invalid_geometry_and_out_of_scope_references_fail_validation() {
        let t = office();
        let root = t.path().join("film");
        for (old, new) in [
            ("location_id: office", "location_id: other"),
            ("ada: desk", "ada: door"),
            ("bo: shelf", "unknown: shelf"),
            ("0.3, 0.7", "-0.3, 0.7"),
            ("0.3, 0.7", "0.7, 0.3"),
            ("default_view: wide", "default_view: unknown"),
            ("entity: office", "entity: harbor"),
            ("role: location-master", "role: face-master"),
            ("points:", "tolerance: 0\n    points:"),
            ("points:", "offsets:"),
        ] {
            fs::write(
                root.join("locations/office/spatial.yaml"),
                LAYOUT.replace(old, new),
            )
            .unwrap();
            let p = Project::load(&root).unwrap();
            assert!(
                p.diagnostics
                    .iter()
                    .any(|d| d.code == "INVALID_SPATIAL_LAYOUT"),
                "{new}"
            );
            assert!(p.ensure_valid().is_err());
        }
    }

    #[test]
    fn view_must_exist_and_cannot_override_explicit_pins() {
        let t = office();
        let p = Project::load(&t.path().join("film")).unwrap();
        let scene = &p.scenes[0];
        let mut shot = scene.shots[0].metadata.clone();
        shot.location = Some("office".into());
        shot.spatial_view = Some("missing".into());
        assert!(resolve(&p, scene, &shot).is_err());
        shot.spatial_view = Some("wide".into());
        shot.reference_requirements.push(crate::ReferenceNeed {
            entity: "office".into(),
            role: "location-master".into(),
            asset_id: Some("office-other-v002".into()),
        });
        assert!(resolve(&p, scene, &shot).is_err());
    }
}
