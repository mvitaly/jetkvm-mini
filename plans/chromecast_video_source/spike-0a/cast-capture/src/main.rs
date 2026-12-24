use std::fs::File;
use std::io::Write;
use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use cast_replay::{Identity, ReplayConfig, ReplayProvider};
use castaway_core::{
    FrameSource, MediaPorts, PortRange, ProtocolKind, SessionEvent, SessionSink, SourceAdapter,
    SourceId, VideoCodec,
};
use proto_cast::{CastIdentity, CastReceiver};
use tokio::sync::mpsc;
use tracing::info;

const MAX_SAVED_BYTES: usize = 100 * 1024 * 1024;

async fn capture_video(source: FrameSource, run: String, session: u32) -> Result<()> {
    let FrameSource::Encoded(mut frames) = source else {
        return Ok(());
    };
    let mut file: Option<File> = None;
    let (mut count, mut keys, mut bytes) = (0u64, 0u64, 0usize);
    let started = Instant::now();
    while let Some(frame) = frames.recv().await {
        if count == 0 {
            info!(
                "CAPTURE session {session}: first frame, codec {:?}",
                frame.video_codec
            );
            if frame.video_codec == Some(VideoCodec::H264) {
                file = Some(File::create(format!("/out/{run}-{session}.h264"))?);
            }
        }
        count += 1;
        keys += u64::from(frame.keyframe);
        bytes += frame.data.len();
        if bytes <= MAX_SAVED_BYTES {
            if let Some(file) = file.as_mut() {
                file.write_all(&frame.data)?;
            }
        }
        if count % 150 == 0 {
            let secs = started.elapsed().as_secs_f64();
            info!(
                "CAPTURE session {session}: {count} frames, {keys} keyframes, {:.1} fps, {:.0} kbit/s",
                count as f64 / secs,
                bytes as f64 * 8.0 / 1000.0 / secs
            );
        }
    }
    info!("CAPTURE session {session}: ended after {count} frames");
    Ok(())
}

async fn drain(source: FrameSource) {
    if let FrameSource::Encoded(mut frames) = source {
        while frames.recv().await.is_some() {}
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_env_filter("info,proto_cast::actor=trace")
        .init();

    let name = std::env::var("CAST_NAME")?;
    let id = std::env::var("CAST_ID")?;
    let run = std::env::var("CAST_RUN")?;
    let provider = ReplayProvider::resolve(ReplayConfig {
        network: false,
        cache_path: None,
        crl_cache_path: None,
        airserver_db_path: None,
        identity_order: vec![Identity::Cks],
        ..ReplayConfig::default()
    })
    .await?;
    let identity = CastIdentity::replay(Arc::new(provider));
    info!("CAPTURE identity: {}", identity.describe());

    let receiver = Arc::new(CastReceiver::new(
        proto_cast::actor::default_listen_addr(),
        name,
        id,
        identity,
        MediaPorts::Range(PortRange::new(41000, 41031)?),
    )?);
    let (tx, mut rx) = mpsc::channel(64);
    let sink = SessionSink::new(SourceId::new(ProtocolKind::Cast, "listener"), tx);
    tokio::spawn(async move {
        if let Err(e) = receiver.run(sink).await {
            tracing::error!("CAPTURE receiver stopped: {e}");
            std::process::exit(1);
        }
    });

    let mut session = 0;
    while let Some(message) = rx.recv().await {
        if let SessionEvent::Mirror { video, audio } = message.event {
            session += 1;
            info!("CAPTURE session {session}: mirroring started");
            let run = run.clone();
            tokio::spawn(async move {
                if let Err(e) = capture_video(video, run, session).await {
                    tracing::error!("CAPTURE session {session}: {e}");
                }
            });
            if let Some(audio) = audio {
                tokio::spawn(drain(audio.source));
            }
        }
    }
    Ok(())
}
