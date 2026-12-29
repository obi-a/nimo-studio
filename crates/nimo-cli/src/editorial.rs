use clap::Subcommand;
use nimo_core::{Project, Result};
use nimo_media::Ffmpeg;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

#[derive(Debug, Subcommand)]
pub enum MediaCommand {
    Inspect {
        source: String,
    },
    Frames {
        source: String,
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        #[arg(long, default_value_t = 5.0)]
        end: f64,
        #[arg(long, default_value_t = 2.0)]
        fps: f64,
    },
    ContactSheet {
        source: String,
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        #[arg(long, default_value_t = 5.0)]
        end: f64,
        #[arg(long, default_value_t = 2.0)]
        fps: f64,
    },
    Waveform {
        source: String,
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        #[arg(long, default_value_t = 5.0)]
        end: f64,
    },
    Audio {
        source: String,
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        #[arg(long, default_value_t = 5.0)]
        end: f64,
    },
    /// Import an explicitly supplied recording as an unapproved sound candidate.
    Import {
        file: PathBuf,
        #[arg(long,value_parser=["ambience","effect","music"])]
        kind: String,
        #[arg(long,default_value="unknown",value_parser=["unknown","original-fiction","licensed","consented"])]
        rights: String,
        #[arg(long)]
        fixture: bool,
    },
    /// Record the director's approval of a rights-cleared sound asset.
    Approve {
        asset_id: String,
        #[arg(long)]
        confirm: bool,
    },
}
#[derive(Debug, Subcommand)]
pub enum EditCommand {
    Init {
        scene_id: String,
    },
    Show {
        plan: PathBuf,
    },
    Validate {
        plan: PathBuf,
    },
    Render {
        plan: PathBuf,
    },
    Versions {
        scene_id: String,
    },
    Compare {
        scene_id: String,
        #[arg(long)]
        from: u32,
        #[arg(long)]
        to: u32,
    },
}
#[derive(Debug, Subcommand)]
pub enum FilmCommand {
    Validate { plan: PathBuf },
    Render { plan: PathBuf },
}

pub fn media(project: &Project, command: &MediaCommand) -> Result<Value> {
    let ff = Ffmpeg::default();
    match command {
        MediaCommand::Inspect { source } => nimo_editor::inspection::inspect(project, source, &ff),
        MediaCommand::Frames {
            source,
            start,
            end,
            fps,
        } => nimo_editor::inspection::extract(project, source, "frames", *start, *end, *fps, &ff),
        MediaCommand::ContactSheet {
            source,
            start,
            end,
            fps,
        } => nimo_editor::inspection::extract(
            project,
            source,
            "contact-sheet",
            *start,
            *end,
            *fps,
            &ff,
        ),
        MediaCommand::Waveform { source, start, end } => {
            nimo_editor::inspection::extract(project, source, "waveform", *start, *end, 1.0, &ff)
        }
        MediaCommand::Audio { source, start, end } => {
            nimo_editor::inspection::extract(project, source, "audio", *start, *end, 1.0, &ff)
        }
        MediaCommand::Import {
            file,
            kind,
            rights,
            fixture,
        } => nimo_editor::import_audio(project, file, kind, rights, *fixture, &ff),
        MediaCommand::Approve { asset_id, confirm } => {
            nimo_editor::approve_audio(project, asset_id, *confirm)
        }
    }
}
pub fn edit(project: &Project, command: &EditCommand) -> Result<Value> {
    let ff = Ffmpeg::default();
    match command {
        EditCommand::Init { scene_id } => nimo_editor::init(project, scene_id, &ff),
        EditCommand::Show { plan } => Ok(serde_json::to_value(nimo_editor::read_plan(
            project, plan,
        )?)?),
        EditCommand::Validate { plan } => {
            let p = nimo_editor::read_plan(project, plan)?;
            let v = nimo_editor::validate(project, &p, &ff)?;
            Ok(
                json!({"valid":true,"frames":v.frames,"fixture":v.fixture,"warnings":v.warnings,"status":"provisional"}),
            )
        }
        EditCommand::Render { plan } => {
            nimo_editor::render(project, &nimo_editor::read_plan(project, plan)?, &ff)
        }
        EditCommand::Versions { scene_id } => nimo_editor::versions(project, scene_id),
        EditCommand::Compare { scene_id, from, to } => {
            nimo_editor::compare(project, scene_id, *from, *to)
        }
    }
}
pub fn film(project: &Project, command: &FilmCommand) -> Result<Value> {
    let (FilmCommand::Validate { plan } | FilmCommand::Render { plan }) = command;
    let path = nimo_core::fs::safe_join(&project.root, plan)?;
    if fs::metadata(&path)?.len() > 4 * 1024 * 1024 {
        return Err(nimo_core::Error::new(
            2,
            "INVALID_FILM",
            "Film plan may be at most 4 MiB",
        ));
    }
    let p: nimo_editor::FilmPlan = serde_json::from_slice(&fs::read(path)?).map_err(|_| {
        nimo_core::Error::new(2, "INVALID_FILM", "Expected a nimo-film/0.1 JSON plan")
    })?;
    match command {
        FilmCommand::Validate { .. } => nimo_editor::validate_film(project, &p, &Ffmpeg::default()),
        FilmCommand::Render { .. } => nimo_editor::render_film(project, &p, &Ffmpeg::default()),
    }
}
