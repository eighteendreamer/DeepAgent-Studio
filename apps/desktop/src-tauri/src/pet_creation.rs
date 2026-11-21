//! Local media processing for the first desktop pet pack format.
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

use crate::pet_store::{managed_path, CustomManifest, Rect, CUSTOM_HEIGHT, CUSTOM_WIDTH};

const SAMPLE_WIDTH: usize = 640;
const SAMPLE_HEIGHT: usize = 360;
const FPS: usize = 16;
const MAX_FRAMES: usize = 160;
const MAX_SOURCE_BYTES: u64 = 128 * 1024 * 1024;
const BASELINE: usize = 318;

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceOptions {
    pub green_screen: bool,
    pub flip_run: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub(crate) id: String,
    pub(crate) root: PathBuf,
}

#[derive(Clone, Copy)]
struct Bounds {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

fn bounds_at(frame: &[u8]) -> Option<Bounds> {
    let mut bounds = Bounds {
        left: SAMPLE_WIDTH,
        top: SAMPLE_HEIGHT,
        right: 0,
        bottom: 0,
    };
    let mut count = 0;
    for (index, pixel) in frame.chunks_exact(4).enumerate() {
        if pixel[3] < 96 {
            continue;
        }
        let (x, y) = (index % SAMPLE_WIDTH, index / SAMPLE_WIDTH);
        bounds.left = bounds.left.min(x);
        bounds.right = bounds.right.max(x + 1);
        bounds.top = bounds.top.min(y);
        bounds.bottom = bounds.bottom.max(y + 1);
        count += 1;
    }
    (count >= 64 && count < SAMPLE_WIDTH * SAMPLE_HEIGHT * 9 / 10).then_some(bounds)
}

fn layout(frames: &[u8]) -> Result<(Bounds, usize, usize), String> {
    let frame_size = SAMPLE_WIDTH * SAMPLE_HEIGHT * 4;
    let mut per_frame = frames.chunks_exact(frame_size).map(bounds_at);
    let Some(Some(mut all)) = per_frame.next() else {
        return Err("首帧未检测到可用的透明角色，请检查绿幕或透明设置".into());
    };
    let mut heights = vec![all.bottom - all.top];
    for bounds in per_frame {
        let bounds = bounds.ok_or("动作中存在空白帧或不透明背景")?;
        all.left = all.left.min(bounds.left);
        all.top = all.top.min(bounds.top);
        all.right = all.right.max(bounds.right);
        all.bottom = all.bottom.max(bounds.bottom);
        heights.push(bounds.bottom - bounds.top);
    }
    if heights.len() < 2 {
        return Err("动作视频太短".into());
    }
    heights.sort_unstable();
    let width = all.right - all.left;
    let height = all.bottom - all.top;
    let scale = (260.0 / heights[heights.len() / 2] as f64)
        .min(580.0 / width as f64)
        .min(300.0 / height as f64);
    Ok((
        all,
        ((width as f64 * scale).round() as usize).max(2),
        ((height as f64 * scale).round() as usize).max(2),
    ))
}

fn ffmpeg_command(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command.args([
        "-hide_banner",
        "-nostdin",
        "-loglevel",
        "error",
        "-filter_threads",
        "1",
        "-y",
    ]);
    command
}

fn run(mut command: Command, step: &str) -> Result<Vec<u8>, String> {
    let output = command
        .output()
        .map_err(|error| format!("{step}：{error}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "{step}：{}",
            detail.lines().take(4).collect::<Vec<_>>().join(" ")
        ));
    }
    Ok(output.stdout)
}

fn decode(exe: &Path, path: &Path, green_screen: bool) -> Result<Vec<u8>, String> {
    let metadata = path
        .metadata()
        .map_err(|e| format!("读取动作素材失败：{e}"))?;
    if !path.is_absolute() || !metadata.is_file() || metadata.len() > MAX_SOURCE_BYTES {
        return Err("动作素材必须是本地视频，且不超过 128 MiB".into());
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut command = ffmpeg_command(exe);
    command.args([
        "-max_alloc",
        "134217728",
        "-protocol_whitelist",
        "file",
        "-threads",
        "2",
    ]);
    match extension.as_str() {
        "webm" => {
            command.args(["-f", "matroska"]);
            if !green_screen {
                command.args(["-c:v", "libvpx-vp9"]);
            }
        }
        "mov" | "mp4" => {
            command.args(["-f", "mov"]);
        }
        _ => return Err("请选择 WebM、MP4 或 MOV 视频".into()),
    }
    let size = format!("{SAMPLE_WIDTH}:{SAMPLE_HEIGHT}");
    let key = if green_screen {
        ",colorkey=0x00FF00:0.27:0.09"
    } else {
        ""
    };
    let filter = format!("fps={FPS},scale={size}:force_original_aspect_ratio=decrease,format=rgba{key},pad={size}:(ow-iw)/2:(oh-ih)/2:color=black@0");
    command.arg("-i").arg(path).args([
        "-map",
        "0:v:0",
        "-vf",
        &filter,
        "-frames:v",
        &MAX_FRAMES.to_string(),
        "-threads",
        "1",
        "-f",
        "rawvideo",
        "pipe:1",
    ]);
    run(command, "处理动作视频失败")
}

fn export(
    exe: &Path,
    input: &Path,
    output: &Path,
    filter: &str,
    poster: bool,
) -> Result<(), String> {
    let mut command = ffmpeg_command(exe);
    let size = format!("{SAMPLE_WIDTH}x{SAMPLE_HEIGHT}");
    command
        .args([
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgba",
            "-video_size",
            &size,
            "-framerate",
            &FPS.to_string(),
            "-i",
        ])
        .arg(input)
        .args(["-vf", filter]);
    if poster {
        command.args(["-frames:v", "1", "-threads", "1"]);
    } else {
        command.args([
            "-c:v",
            "libvpx-vp9",
            "-pix_fmt",
            "yuva420p",
            "-b:v",
            "0",
            "-crf",
            "30",
            "-deadline",
            "good",
            "-cpu-used",
            "4",
            "-threads",
            "2",
        ]);
    }
    command.arg(output);
    run(command, "导出透明桌宠动画失败").map(|_| ())
}

fn process(
    exe: &Path,
    path: &Path,
    dir: &Path,
    stem: &str,
    green_screen: bool,
    flip: bool,
) -> Result<Rect, String> {
    let frames = decode(exe, path, green_screen)?;
    let (bounds, width, height) = layout(&frames)?;
    let x = (CUSTOM_WIDTH as usize - width) / 2;
    let y = BASELINE - height;
    let filter = format!("crop={}:{}:{}:{}:exact=1,scale={width}:{height},pad={CUSTOM_WIDTH}:{CUSTOM_HEIGHT}:{}:{}:color=black@0,setsar=1",
        bounds.right-bounds.left, bounds.bottom-bounds.top, bounds.left, bounds.top,
        x, y);
    let filter = if flip {
        format!("{filter},hflip")
    } else {
        filter
    };
    let sample = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    std::fs::write(sample.path(), frames).map_err(|e| e.to_string())?;
    export(
        exe,
        sample.path(),
        &dir.join(format!("{stem}.webm")),
        &filter,
        false,
    )?;
    if stem == "idle" {
        export(exe, sample.path(), &dir.join("poster.png"), &filter, true)?;
    }
    Ok(Rect {
        x: x as f64,
        y: y as f64,
        width: width as f64,
        height: height as f64,
    })
}

pub fn prepare(
    root: &Path,
    exe: &Path,
    name: &str,
    idle: &Path,
    running: &Path,
    nap: Option<&Path>,
    options: SourceOptions,
) -> Result<Preview, String> {
    let name = name.trim();
    CustomManifest::validate_name(name)?;
    let staging = managed_path(root, "staging")?;
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let stage = tempfile::Builder::new()
        .prefix("pet-")
        .rand_bytes(12)
        .tempdir_in(staging)
        .map_err(|e| e.to_string())?;
    let hit_box = process(exe, idle, stage.path(), "idle", options.green_screen, false)?;
    process(
        exe,
        running,
        stage.path(),
        "run",
        options.green_screen,
        options.flip_run,
    )?;
    if let Some(nap) = nap {
        process(exe, nap, stage.path(), "nap", options.green_screen, false)?;
    }
    let manifest = serde_json::to_vec(&CustomManifest {
        version: 1,
        name: name.into(),
        hit_box,
        nap: nap.is_some(),
    })
    .map_err(|e| e.to_string())?;
    std::fs::write(stage.path().join("character.json"), manifest).map_err(|e| e.to_string())?;
    let id = stage
        .path()
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("桌宠制作编号无效")?
        .to_owned();
    Ok(Preview {
        id,
        root: stage.keep(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pet_store::{PetStore, Preferences};

    #[test]
    fn keys_green_screen_and_rejects_opaque_motion() {
        let Some(exe) = std::env::var_os("TEST_FFMPEG").map(PathBuf::from) else {
            eprintln!("Skipping native media round trip: set TEST_FFMPEG");
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join("generated.mp4");
        let mut create = ffmpeg_command(&exe);
        create
            .args([
                "-f",
                "lavfi",
                "-i",
                "color=c=0x00ff00:s=320x180:r=16:d=0.5",
                "-vf",
                "drawbox=x=96:y=32:w=40:h=120:color=red:t=fill",
                "-c:v",
                "mpeg4",
            ])
            .arg(&input);
        run(create, "create green-screen fixture").unwrap();
        assert!(layout(&decode(&exe, &input, false).unwrap()).is_err());
        let preview = prepare(
            tmp.path(),
            &exe,
            "Green",
            &input,
            &input,
            Some(&input),
            SourceOptions {
                green_screen: true,
                flip_run: true,
            },
        )
        .unwrap();
        let video = |name| decode(&exe, &preview.root.join(name), false).unwrap();
        let first = |bytes: Vec<u8>| bounds_at(&bytes[..SAMPLE_WIDTH * SAMPLE_HEIGHT * 4]).unwrap();
        let idle = first(video("idle.webm"));
        let run = first(video("run.webm"));
        assert!(idle.bottom.abs_diff(run.bottom) <= 2);
        assert!(idle.bottom.abs_diff(BASELINE) <= 2);
        assert!(idle.left.abs_diff(SAMPLE_WIDTH - run.right) <= 2);
        let store = PetStore::new(tmp.path().into(), PathBuf::new());
        store.discard_preview(&preview.id).unwrap();
        assert!(!preview.root.exists());
    }

    #[test]
    fn imports_bundled_motion_and_persists_custom_selection() {
        let Some(exe) = std::env::var_os("TEST_FFMPEG").map(PathBuf::from) else {
            eprintln!("Skipping native media round trip: set TEST_FFMPEG");
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/pets/dsh-pet");
        let preview = prepare(
            tmp.path(),
            &exe,
            "Fixture",
            &source.join("webm/待机呼吸休闲.webm"),
            &source.join("webm/原地左转奔跑.webm"),
            Some(&source.join("webm/原地小憩沉眠.webm")),
            SourceOptions {
                green_screen: false,
                flip_run: false,
            },
        )
        .unwrap();
        let mut store = PetStore::new(tmp.path().into(), source.clone());
        let installed = store.install_custom(&preview.id).unwrap();
        assert!(!preview.root.exists());
        assert!(store.install_custom(&preview.id).is_err());
        store
            .save(Preferences {
                character_id: installed.id.clone(),
                enabled: true,
                ..Preferences::default()
            })
            .unwrap();
        let mut restarted = PetStore::new(tmp.path().into(), source);
        assert_eq!(restarted.preferences().unwrap().character_id, installed.id);
        let catalog = restarted.snapshot_assets();
        let character = catalog
            .characters
            .iter()
            .find(|character| character.id == installed.id)
            .unwrap();
        assert!(tmp.path().join(&character.thumbnail).is_file());
        assert!(character.actions.contains_key("原地小憩沉眠"));
        for action in character.actions.values() {
            let frames = decode(&exe, &tmp.path().join(&action.file), false).unwrap();
            let bounds = bounds_at(&frames[..SAMPLE_WIDTH * SAMPLE_HEIGHT * 4]).unwrap();
            assert!(bounds.bottom <= BASELINE + 2);
            assert!(bounds.bottom > BASELINE - 25);
        }
    }
}
