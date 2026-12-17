//! Local fixed-camera checks. Texture matches are evidence for a reviewer, never approvals.
use super::{Ffmpeg, run};
use nimo_core::{Error, Result, spatial::View};
use serde_json::{Value, json};
use std::{path::Path, process::Command};

const WIDTH: usize = 192;
const HEIGHT: usize = 108;
const SIZE: usize = WIDTH * HEIGHT;
const R: usize = 6;
const SIDE: usize = 2 * R + 1;
const SAMPLES: usize = 9;

type Point = [f64; 2];
type Patch = [i32; SIDE * SIDE];

fn patch(image: &[u8], x: usize, y: usize) -> Patch {
    let mut out = [0; SIDE * SIDE];
    for row in 0..SIDE {
        let start = (y + row - R) * WIDTH + x - R;
        for (dst, &src) in out[row * SIDE..]
            .iter_mut()
            .zip(&image[start..start + SIDE])
        {
            *dst = i32::from(src);
        }
    }
    out
}

// Zero-mean normalized cross-correlation tolerates exposure changes. Reject
// flat patches and repeated patterns with two equally plausible matches.
fn locate(master: &[u8], frame: &[u8], point: Point) -> Option<(Point, f64)> {
    let x = (point[0] * WIDTH as f64).round() as usize;
    let y = (point[1] * HEIGHT as f64).round() as usize;
    if !(R..WIDTH - R).contains(&x) || !(R..HEIGHT - R).contains(&y) {
        return None;
    }
    let template = patch(master, x, y);
    let count = template.len() as f64;
    let mean = f64::from(template.iter().sum::<i32>()) / count;
    let energy = f64::from(template.iter().map(|a| a * a).sum::<i32>()) - mean * mean * count;
    if energy < count * 36.0 {
        return None;
    }
    let mut matches = Vec::new();
    for j in y.saturating_sub(18).max(R)..=(y + 18).min(HEIGHT - 1 - R) {
        for i in x.saturating_sub(32).max(R)..=(x + 32).min(WIDTH - 1 - R) {
            let sample = patch(frame, i, j);
            let (mut sum, mut squares, mut product) = (0, 0, 0);
            for (&a, &b) in template.iter().zip(&sample) {
                sum += b;
                squares += b * b;
                product += a * b;
            }
            let norm = f64::from(squares) - f64::from(sum).powi(2) / count;
            if norm < count * 36.0 {
                continue;
            }
            let similarity = (f64::from(product) - mean * f64::from(sum)) / (norm * energy).sqrt();
            if similarity >= 0.68 {
                matches.push((i, j, similarity));
            }
        }
    }
    let &(i, j, score) = matches.iter().max_by(|a, b| a.2.total_cmp(&b.2))?;
    if score < 0.75
        || matches
            .iter()
            .any(|&(u, v, s)| (i.abs_diff(u) > R || j.abs_diff(v) > R) && s > score - 0.06)
    {
        return None;
    }
    Some((
        [
            point[0] + (i as f64 - x as f64) / WIDTH as f64,
            point[1] + (j as f64 - y as f64) / HEIGHT as f64,
        ],
        score,
    ))
}

fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn inspect_frame(view: &View, master: &[u8], frame: &[u8], seconds: f64) -> Value {
    let mut measurements = Vec::new();
    let mut pairs = Vec::new();
    let mut found: Vec<(&String, Point, Point)> = vec![];
    let mut drift = false;
    for (name, &expected) in &view.points {
        let Some((observed, score)) = locate(master, frame, expected) else {
            measurements.push(json!({"anchor":name,"status":"unmatched"}));
            continue;
        };
        let offset = distance(observed, expected);
        drift |= offset > view.tolerance;
        measurements
            .push(json!({"anchor":name,"observed":observed,"offset":offset,"similarity":score}));
        for &(other, a, b) in &found {
            let before = distance(expected, a);
            let after = distance(observed, b);
            // Vector change catches a swivel even when separation is constant.
            let delta = distance(
                [expected[0] - a[0], expected[1] - a[1]],
                [observed[0] - b[0], observed[1] - b[1]],
            );
            drift |= delta > view.tolerance;
            pairs.push(json!({"anchors":[other,name],"expected_spacing":before,"observed_spacing":after,"vector_change":delta}));
        }
        found.push((name, expected, observed));
    }
    let status = if drift {
        "drift"
    } else if found.len() != view.points.len() {
        "uncertain"
    } else {
        "within_tolerance"
    };
    json!({"seconds":seconds,"status":status,"landmarks":measurements,"pairs":pairs})
}

impl Ffmpeg {
    pub fn check_spatial(
        &self,
        video: &Path,
        duration: f64,
        reference: &Path,
        view: &View,
    ) -> Result<Value> {
        if !duration.is_finite()
            || duration <= 0.0
            || duration > 3600.0
            || !(2..=8).contains(&view.points.len())
        {
            return Err(Error::new(
                2,
                "INVALID_SPATIAL_CHECK",
                "Expected a bounded video duration and 2–8 points",
            ));
        }
        let scale = format!("scale={WIDTH}:{HEIGHT}:flags=area,format=gray");
        let master = run(Command::new(&self.ffmpeg)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-protocol_whitelist",
                "file,pipe",
                "-f",
                "image2pipe",
                "-i",
            ])
            .arg(reference)
            .args(["-vf", &scale, "-frames:v", "1", "-f", "rawvideo", "pipe:1"]))?;
        let filter = format!("setpts=PTS-STARTPTS,fps={SAMPLES}/{duration:.6},{scale}");
        let bytes = run(Command::new(&self.ffmpeg)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-protocol_whitelist",
                "file,pipe",
                "-f",
                "mov",
                "-i",
            ])
            .arg(video)
            .args([
                "-map",
                "0:v:0",
                "-an",
                "-vf",
                &filter,
                "-frames:v",
                &SAMPLES.to_string(),
                "-f",
                "rawvideo",
                "pipe:1",
            ]))?;
        if master.len() != SIZE || bytes.is_empty() || !bytes.len().is_multiple_of(SIZE) {
            return Err(Error::new(
                8,
                "SPATIAL_SAMPLING_FAILED",
                "Unable to sample the approved still or video",
            ));
        }
        let frames: Vec<_> = bytes
            .as_chunks::<SIZE>()
            .0
            .iter()
            .enumerate()
            .map(|(i, frame)| {
                inspect_frame(
                    view,
                    &master,
                    frame,
                    (i as f64 + 0.5) * duration / SAMPLES as f64,
                )
            })
            .collect();
        let status = if frames.iter().any(|f| f["status"] == "drift") {
            "drift"
        } else if frames.len() != SAMPLES || frames.iter().any(|f| f["status"] == "uncertain") {
            "uncertain"
        } else {
            "within_tolerance"
        };
        Ok(
            json!({"status":status,"method":"fixed_view_template_matching","tolerance":view.tolerance,"frames":frames,"requires_review":true}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn view() -> View {
        View {
            direction: "Locked view across the table".into(),
            points: BTreeMap::from([("left".into(), [0.25, 0.5]), ("right".into(), [0.75, 0.5])]),
            tolerance: 0.05,
            references: vec![],
        }
    }

    // Two distinct textured markers on a synthetic set. Offsets in sample pixels.
    fn fixture(left: (isize, isize), right: (isize, isize)) -> Vec<u8> {
        let mut frame = vec![60; SIZE];
        let mut seed = 701_u32;
        for (x, (dx, dy)) in [(48, left), (144, right)] {
            let x = x as isize + dx;
            let y = 54 + dy;
            for row in y - 6..=y + 6 {
                for col in x - 6..=x + 6 {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    frame[row as usize * WIDTH + col as usize] = (seed >> 24) as u8;
                }
            }
        }
        frame
    }

    #[test]
    fn relative_movement_can_fail_even_when_individual_points_are_within_tolerance() {
        let reference = fixture((0, 0), (0, 0));
        let shifted = fixture((6, 0), (-6, 0));
        let report = inspect_frame(&view(), &reference, &shifted, 0.25);
        assert_eq!(report["status"], "drift");
        assert_eq!(report["pairs"][0]["vector_change"], 0.0625);
        let tilted = fixture((0, -4), (0, 4));
        let report = inspect_frame(&view(), &reference, &tilted, 0.5);
        assert_eq!(report["status"], "drift");
        assert!(report["pairs"][0]["observed_spacing"].as_f64().unwrap() - 0.5 < 0.01);
    }

    #[test]
    fn matching_views_and_occlusion_are_distinct() {
        let reference = fixture((0, 0), (0, 0));
        assert_eq!(
            inspect_frame(&view(), &reference, &reference, 0.0)["status"],
            "within_tolerance"
        );
        let mut frame = reference.clone();
        for row in frame.as_chunks_mut::<WIDTH>().0 {
            row[..96].fill(0);
        }
        assert_eq!(
            inspect_frame(&view(), &reference, &frame, 0.0)["status"],
            "uncertain"
        );
        let mut repeated = reference.clone();
        for row in repeated.as_chunks_mut::<WIDTH>().0 {
            row.copy_within(42..55, 62);
        }
        assert_eq!(
            inspect_frame(&view(), &reference, &repeated, 0.0)["status"],
            "uncertain"
        );
    }

    #[test]
    fn local_fixture_video_detects_shift_after_opening_frame() {
        let engine = Ffmpeg::default();
        if !engine.available() {
            assert!(std::env::var_os("NIMO_REQUIRE_FFMPEG").is_none());
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let master = dir.path().join("fixture-0.png");
        let movie = dir.path().join("fixture.mp4");
        for i in 0..9 {
            let frame = fixture((0, 0), if i == 5 { (-16, 0) } else { (0, 0) });
            image::GrayImage::from_raw(WIDTH as u32, HEIGHT as u32, frame)
                .unwrap()
                .save(dir.path().join(format!("fixture-{i}.png")))
                .unwrap();
        }
        run(Command::new(&engine.ffmpeg).current_dir(dir.path()).args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-framerate",
            "9",
            "-i",
            "fixture-%d.png",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-metadata",
            "comment=TEST FIXTURE",
            "fixture.mp4",
        ]))
        .unwrap();
        let report = engine.check_spatial(&movie, 1.0, &master, &view()).unwrap();
        assert_eq!(report["status"], "drift");
        assert_eq!(report["frames"][0]["status"], "within_tolerance");
        assert_eq!(report["frames"][5]["status"], "drift");
        assert_eq!(report["requires_review"], true);
    }
}
