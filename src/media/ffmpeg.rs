use anyhow::{Context, Result, bail};
use std::process::Stdio;
use tokio::{io::AsyncWriteExt, process::Command};

async fn run(buffer: &[u8], args: &[&str]) -> Result<Vec<u8>> {
    let started = std::time::Instant::now();
    let mut child = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-read_ahead_limit",
            "-1",
            "-i",
            "cache:pipe:0",
        ])
        .args(args)
        .arg("pipe:1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;

    let mut stdin = child.stdin.take().context("Failed to open ffmpeg stdin")?;

    let write = async move { stdin.write_all(buffer).await };

    let (written, output) = tokio::join!(write, child.wait_with_output());

    let output = output?;

    if !output.status.success() {
        bail!("FFmpeg failed: {}", String::from_utf8_lossy(&output.stderr));
    }

    if let Err(err) = written
        && err.kind() != std::io::ErrorKind::BrokenPipe
    {
        return Err(err.into());
    }

    tracing::trace!(
        input_bytes = buffer.len(),
        output_bytes = output.stdout.len(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "FFmpeg compression completed"
    );
    Ok(output.stdout)
}

pub(super) async fn compress_audio(buffer: &[u8], duration: u32, bitrate: u32) -> Result<Vec<u8>> {
    run(
        buffer,
        &[
            "-t",
            &duration.to_string(),
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-c:a",
            "libmp3lame",
            "-b:a",
            &format!("{bitrate}k"),
            "-f",
            "mp3",
        ],
    )
    .await
}

pub(super) async fn compress_video(
    buffer: &[u8],
    duration: u32,
    fps: u32,
    width: u32,
    crf: u8,
) -> Result<Vec<u8>> {
    let filter = format!("fps={fps}:eof_action=pass,scale='trunc(min({width},iw)/2)*2':-2");

    run(
        buffer,
        &[
            "-t",
            &duration.to_string(),
            "-map",
            "0:V:0",
            "-map",
            "0:a:0?",
            "-vf",
            &filter,
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "veryfast",
            "-crf",
            &crf.to_string(),
            "-c:a",
            "aac",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-b:a",
            "48k",
            "-movflags",
            "+frag_keyframe+empty_moov",
            "-f",
            "mp4",
        ],
    )
    .await
}
