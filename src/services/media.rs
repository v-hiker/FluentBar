use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::Interface;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as MediaProperties,
    GlobalSystemMediaTransportControlsSessionPlaybackInfo as PlaybackInfo,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IStream, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;

use super::{notifications, post_update_hwnd, MediaArtwork, MediaInfo, MediaTimeline, SystemState};

const ARTWORK_EDGE: u32 = 256;
const MAX_ARTWORK_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ARTWORK_PIXELS: u64 = 32 * 1024 * 1024;
const ARTWORK_RETRY: Duration = Duration::from_secs(8);
const FILETIME_EPOCH_OFFSET: i128 = 116_444_736_000_000_000;
const TICKS_PER_MS: i64 = 10_000;

#[derive(Clone, Copy)]
pub(super) enum MediaCommand {
    PlayPause,
    Previous,
    Next,
}

enum Work {
    Refresh,
    Command(MediaCommand),
}

pub(super) struct MediaWorker {
    sender: mpsc::Sender<Work>,
    refresh_queued: Arc<AtomicBool>,
    visible: Arc<AtomicBool>,
}

impl MediaWorker {
    pub(super) fn start(
        state: Arc<Mutex<SystemState>>,
        notify: Arc<AtomicIsize>,
        shutdown: Arc<AtomicBool>,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let refresh_queued = Arc::new(AtomicBool::new(false));
        let visible = Arc::new(AtomicBool::new(false));
        let queued_bg = Arc::clone(&refresh_queued);
        let visible_bg = Arc::clone(&visible);
        let _ = std::thread::Builder::new()
            .name("fluentbar-media".into())
            .spawn(move || {
                if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                    return;
                }
                let mut reader = MediaReader::default();
                while let Ok(work) = receiver.recv() {
                    if shutdown.load(Ordering::Acquire) {
                        break;
                    }
                    match work {
                        Work::Refresh => queued_bg.store(false, Ordering::Release),
                        Work::Command(command) => {
                            reader.command(command);
                            std::thread::sleep(Duration::from_millis(120));
                        }
                    }
                    let next = reader.snapshot(visible_bg.load(Ordering::Acquire));
                    if shutdown.load(Ordering::Acquire) {
                        break;
                    }
                    let changed = state.lock().ok().is_some_and(|mut state| {
                        let changed = media_changed(&state.media, &next, Instant::now());
                        state.media = next;
                        changed
                    });
                    if changed {
                        post_update_hwnd(notify.load(Ordering::Acquire));
                    }
                }
                drop(reader);
                unsafe { CoUninitialize() };
            });
        Self {
            sender,
            refresh_queued,
            visible,
        }
    }

    pub(super) fn set_visible(&self, visible: bool) {
        self.visible.store(visible, Ordering::Release);
    }

    pub(super) fn refresh(&self) {
        if !self.refresh_queued.swap(true, Ordering::AcqRel)
            && self.sender.send(Work::Refresh).is_err()
        {
            self.refresh_queued.store(false, Ordering::Release);
        }
    }

    pub(super) fn command(&self, command: MediaCommand) {
        let _ = self.sender.send(Work::Command(command));
    }
}

#[derive(Debug, PartialEq, Eq)]
struct TrackKey {
    source: String,
    title: String,
    artist: String,
    album: String,
    number: i32,
}

#[derive(Default)]
struct MediaReader {
    manager: Option<SessionManager>,
    artwork_track: Option<TrackKey>,
    artwork: Option<Arc<MediaArtwork>>,
    artwork_retry_at: Option<Instant>,
}

impl MediaReader {
    fn session(&mut self) -> Option<Session> {
        if self.manager.is_none() {
            self.manager = SessionManager::RequestAsync().ok()?.get().ok();
        }
        self.manager.as_ref()?.GetCurrentSession().ok()
    }

    fn snapshot(&mut self, visible: bool) -> MediaInfo {
        let mut media = MediaInfo::default();
        let Some(session) = self.session() else {
            self.artwork_track = None;
            self.artwork = None;
            self.artwork_retry_at = None;
            return media;
        };
        let source = session
            .SourceAppUserModelId()
            .map(|id| id.to_string())
            .unwrap_or_default();
        if !source.is_empty() {
            media.source_name = notifications::resolve_app_display_name(&source);
        }
        let info = session.GetPlaybackInfo().ok();
        if let Some(info) = info.as_ref() {
            let status = info.PlaybackStatus().ok();
            media.playing = status == Some(PlaybackStatus::Playing);
            media.paused = status == Some(PlaybackStatus::Paused);
            media.active = media.playing || media.paused;
            if let Ok(controls) = info.Controls() {
                media.can_play_pause = controls.IsPlayPauseToggleEnabled().unwrap_or(false)
                    || if media.playing {
                        controls.IsPauseEnabled()
                    } else {
                        controls.IsPlayEnabled()
                    }
                    .unwrap_or(false);
                media.can_previous = controls.IsPreviousEnabled().unwrap_or(false);
                media.can_next = controls.IsNextEnabled().unwrap_or(false);
            }
        }
        if let Some(props) = session
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| op.get().ok())
        {
            media.title = props
                .Title()
                .map(|value| value.to_string())
                .unwrap_or_default();
            media.artist = props
                .Artist()
                .map(|value| value.to_string())
                .unwrap_or_default();
            media.album = props
                .AlbumTitle()
                .map(|value| value.to_string())
                .unwrap_or_default();
            media.active |=
                !media.title.is_empty() || !media.artist.is_empty() || !media.album.is_empty();
            let track = TrackKey {
                source,
                title: media.title.clone(),
                artist: media.artist.clone(),
                album: media.album.clone(),
                number: props.TrackNumber().unwrap_or_default(),
            };
            if self.artwork_track.as_ref() != Some(&track) {
                self.artwork_track = Some(track);
                self.artwork = None;
                self.artwork_retry_at = None;
            }
            if visible
                && media.active
                && self.artwork.is_none()
                && self
                    .artwork_retry_at
                    .is_none_or(|retry_at| Instant::now() >= retry_at)
            {
                self.artwork = decode_artwork(&props).map(Arc::new);
                self.artwork_retry_at = self
                    .artwork
                    .is_none()
                    .then(|| Instant::now() + ARTWORK_RETRY);
            }
            media.artwork = self.artwork.clone();
        }
        if visible && media.active {
            media.timeline = read_timeline(&session, info.as_ref(), media.playing);
        }
        media
    }

    fn command(&mut self, command: MediaCommand) {
        let Some(session) = self.session() else {
            return;
        };
        let request = match command {
            MediaCommand::Previous => session.TrySkipPreviousAsync(),
            MediaCommand::Next => session.TrySkipNextAsync(),
            MediaCommand::PlayPause => {
                let toggled = session
                    .TryTogglePlayPauseAsync()
                    .ok()
                    .and_then(|op| op.get().ok());
                if toggled == Some(true) {
                    return;
                }
                let Some(info) = session.GetPlaybackInfo().ok() else {
                    return;
                };
                let Some(controls) = info.Controls().ok() else {
                    return;
                };
                match info.PlaybackStatus().ok() {
                    Some(PlaybackStatus::Playing) if controls.IsPauseEnabled().unwrap_or(false) => {
                        session.TryPauseAsync()
                    }
                    Some(_) if controls.IsPlayEnabled().unwrap_or(false) => session.TryPlayAsync(),
                    _ => return,
                }
            }
        };
        if let Ok(op) = request {
            let _ = op.get();
        }
    }
}

fn read_timeline(
    session: &Session,
    playback: Option<&PlaybackInfo>,
    playing: bool,
) -> Option<MediaTimeline> {
    let timeline = session.GetTimelineProperties().ok()?;
    let start = timeline.StartTime().ok()?.Duration;
    let end = timeline.EndTime().ok()?.Duration;
    let position = timeline.Position().ok()?.Duration;
    let anchor = Instant::now();
    let rate = if playing {
        playback
            .and_then(|info| info.PlaybackRate().ok())
            .and_then(|value| value.Value().ok())
            .filter(|value| value.is_finite())
    } else {
        None
    };
    let playback_sample = rate.and_then(|rate| {
        let updated = timeline.LastUpdatedTime().ok()?.UniversalTime;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_nanos()
            / 100;
        // Skip extrapolation when the producer omitted or supplied an invalid timestamp.
        if updated <= 0 {
            return None;
        }
        let elapsed_ticks =
            (now as i128 + FILETIME_EPOCH_OFFSET).checked_sub(i128::from(updated))?;
        if elapsed_ticks < 0 {
            return None;
        }
        Some((rate, elapsed_ticks))
    });
    timeline_from_ticks(start, end, position, anchor, playback_sample)
}

fn timeline_from_ticks(
    start: i64,
    end: i64,
    position: i64,
    anchor: Instant,
    playback_sample: Option<(f64, i128)>,
) -> Option<MediaTimeline> {
    let duration = u64::try_from(end.checked_sub(start)? / TICKS_PER_MS).ok()?;
    if duration == 0 {
        return None;
    }
    let offset = position.saturating_sub(start).max(0) as f64 / TICKS_PER_MS as f64;
    let offset = offset
        + playback_sample.map_or(0.0, |(rate, elapsed)| {
            elapsed as f64 / TICKS_PER_MS as f64 * rate
        });
    Some(MediaTimeline::new(
        duration,
        offset as u64,
        anchor,
        playback_sample.map(|sample| sample.0),
    ))
}

fn decode_artwork(properties: &MediaProperties) -> Option<MediaArtwork> {
    let stream = properties
        .Thumbnail()
        .ok()?
        .OpenReadAsync()
        .ok()?
        .get()
        .ok()?;
    if !(1..=MAX_ARTWORK_BYTES).contains(&stream.Size().ok()?) {
        return None;
    }
    unsafe {
        let stream: IStream = CreateStreamOverRandomAccessStream(&stream).ok()?;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).ok()?;
        let pixels = u64::from(width) * u64::from(height);
        if !(1..=MAX_ARTWORK_PIXELS).contains(&pixels) {
            return None;
        }
        let scale = (f64::from(ARTWORK_EDGE) / f64::from(width.max(height))).min(1.0);
        let scaled_width = (f64::from(width) * scale).round().max(1.0) as u32;
        let scaled_height = (f64::from(height) * scale).round().max(1.0) as u32;
        let source: IWICBitmapSource = if scale < 1.0 {
            let scaler = factory.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(
                    &frame,
                    scaled_width,
                    scaled_height,
                    WICBitmapInterpolationModeFant,
                )
                .ok()?;
            scaler.cast().ok()?
        } else {
            frame.cast().ok()?
        };
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let stride = scaled_width * 4;
        let mut pixels = vec![0u8; (scaled_height * stride) as usize];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut pixels)
            .ok()?;
        Some(MediaArtwork {
            width: scaled_width,
            height: scaled_height,
            pixels,
        })
    }
}

fn media_changed(before: &MediaInfo, after: &MediaInfo, now: Instant) -> bool {
    if !before.active && !after.active {
        return false;
    }
    before.active != after.active
        || before.playing != after.playing
        || before.paused != after.paused
        || before.title != after.title
        || before.artist != after.artist
        || before.album != after.album
        || before.source_name != after.source_name
        || before.can_play_pause != after.can_play_pause
        || before.can_previous != after.can_previous
        || before.can_next != after.can_next
        || match (&before.artwork, &after.artwork) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (None, None) => false,
            _ => true,
        }
        || match (&before.timeline, &after.timeline) {
            (Some(a), Some(b)) => {
                a.duration_ms != b.duration_ms
                    || a.position_ms(now).abs_diff(b.position_ms(now)) >= 500
            }
            (None, None) => false,
            _ => true,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_requires_a_duration_and_uses_a_real_playback_anchor() {
        let now = Instant::now();
        assert!(timeline_from_ticks(0, 0, 0, now, None).is_none());
        let timeline = timeline_from_ticks(
            5_000 * TICKS_PER_MS,
            65_000 * TICKS_PER_MS,
            10_000 * TICKS_PER_MS,
            now,
            Some((2.0, 2_000 * i128::from(TICKS_PER_MS))),
        )
        .unwrap();
        assert_eq!(timeline.duration_ms, 60_000);
        assert_eq!(timeline.position_ms(now), 9_000);
        assert_eq!(
            timeline.position_ms(now + Duration::from_millis(500)),
            10_000
        );
        assert_eq!(timeline.position_ms(now + Duration::from_secs(50)), 60_000);
        assert!(timeline.is_advancing(now));
        assert!(!timeline.is_advancing(now + Duration::from_secs(50)));

        let paused = MediaTimeline::new(60_000, 9_000, now, None);
        assert_eq!(paused.position_ms(now + Duration::from_secs(5)), 9_000);
        assert!(!paused.is_advancing(now));
    }

    #[test]
    fn steady_timeline_refresh_does_not_publish_a_general_state_update() {
        let now = Instant::now();
        let next = now + Duration::from_secs(4);
        let previous = MediaInfo {
            active: true,
            playing: true,
            timeline: Some(MediaTimeline::new(60_000, 1_000, now, Some(1.0))),
            ..MediaInfo::default()
        };
        let refreshed = MediaInfo {
            timeline: Some(MediaTimeline::new(60_000, 5_000, next, Some(1.0))),
            ..previous.clone()
        };
        assert!(!media_changed(&previous, &refreshed, next));

        let sought = MediaInfo {
            timeline: Some(MediaTimeline::new(60_000, 20_000, next, Some(1.0))),
            ..refreshed
        };
        assert!(media_changed(&previous, &sought, next));
    }
}
