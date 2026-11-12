//! Deterministic screenplay dialogue checks; models cannot approve omissions or rewrites.
use crate::{Dialogue, Error, Result, SceneMeta};

fn unresolved(message: &str) -> Error {
    Error::new(4, "DIALOGUE_UNRESOLVED", message)
}

/// Read canonical turns from frontmatter `dialogue`, or the Markdown Dialogue section.
/// Ambiguous display names require an explicit `speaker_map`; no identity is guessed.
pub fn dialogue(scene: &SceneMeta, body: &str) -> Result<Vec<Dialogue>> {
    let turns = if let Some(value) = scene.extra.get("dialogue") {
        serde_json::from_value::<Vec<Dialogue>>(value.clone())
            .map_err(|_| unresolved("Scene dialogue must contain canonical speaker/text turns"))?
    } else {
        let mut turns: Vec<Dialogue> = vec![];
        let mut in_dialogue = false;
        for line in body.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                in_dialogue = line
                    .trim_start_matches('#')
                    .trim()
                    .eq_ignore_ascii_case("dialogue");
                continue;
            }
            if !in_dialogue || line.is_empty() {
                continue;
            }
            let (label, text) = line.strip_prefix("**")
                .and_then(|s| s.split_once(":**").or_else(|| s.split_once("**:")))
                .or_else(|| line.split_once(':'))
                .ok_or_else(|| unresolved("Use one SPEAKER: exact text line per turn in ## Dialogue, or scene frontmatter dialogue"))?;
            let label = label.trim();
            let speaker = scene.characters.iter().find(|id| id.eq_ignore_ascii_case(label))
                .cloned().or_else(|| scene.extra.get("speaker_map")?.as_object()?.iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(label))?.1.as_str().map(str::to_owned))
                .ok_or_else(|| unresolved("Map each screenplay speaker label to a canonical character ID with scene speaker_map"))?;
            turns.push(Dialogue {
                speaker,
                text: text.trim().to_owned(),
                offset_seconds: None,
            });
        }
        turns
    };
    if scene.requires_dialogue && turns.is_empty() {
        return Err(unresolved(
            "Declare exact scene dialogue before planning or generation",
        ));
    }
    if turns
        .iter()
        .any(|t| !scene.characters.contains(&t.speaker) || t.text.trim().is_empty())
    {
        return Err(unresolved(
            "Scene dialogue needs nonempty text and declared canonical character IDs",
        ));
    }
    Ok(turns)
}

/// A full plan must cover every source turn exactly once, in screenplay order.
/// A partial proposal must be an ordered subset, with the original speakers and wording.
pub fn validate_assignment(
    scene: &SceneMeta,
    body: &str,
    turns: &[&Dialogue],
    complete: bool,
) -> Result<()> {
    let expected = dialogue(scene, body)?;
    if expected.is_empty() {
        return Ok(());
    }
    let same = |a: &Dialogue, b: &Dialogue| a.speaker == b.speaker && a.text == b.text;
    let valid = if complete {
        expected.len() == turns.len() && expected.iter().zip(turns).all(|(a, b)| same(a, b))
    } else {
        let mut source = expected.iter();
        turns.iter().all(|turn| source.any(|item| same(item, turn)))
    };
    if !valid {
        return Err(Error::new(
            7,
            "DIALOGUE_COVERAGE_MISMATCH",
            "Shot dialogue must preserve screenplay speakers, exact wording, order, and every turn; propose script changes for director approval",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn omissions_reassignments_duplicates_and_reordering_are_blocked() {
        let scene: SceneMeta = serde_json::from_value(serde_json::json!({"id":"SC001","title":"Test","characters":["ada","bo"],"requires_dialogue":true,"speaker_map":{"CAPTAIN":"ada"}})).unwrap();
        let body =
            "## Dialogue\n**CAPTAIN:** Hold course.\n**BO:** Ready.\n## Direction\nWarm light.\n";
        let turns = dialogue(&scene, body).unwrap();
        validate_assignment(&scene, body, &[&turns[0], &turns[1]], true).unwrap();
        for assignment in [
            vec![],
            vec![&turns[0]],
            vec![&turns[1], &turns[0]],
            vec![&turns[0], &turns[0]],
        ] {
            assert_eq!(
                validate_assignment(&scene, body, &assignment, true)
                    .unwrap_err()
                    .code,
                "DIALOGUE_COVERAGE_MISMATCH"
            );
        }
        let mut reassigned = turns[0].clone();
        reassigned.speaker = "bo".into();
        assert!(validate_assignment(&scene, body, &[&reassigned, &turns[1]], true).is_err());
        validate_assignment(&scene, body, &[&turns[1]], false).unwrap();
        assert!(dialogue(&scene, "## Dialogue\n**UNKNOWN:** Hello.\n").is_err());
        assert!(dialogue(&scene, "No source dialogue").is_err());
    }
}
