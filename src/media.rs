use std::io::{self, Cursor};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as MediaProperties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::{AgileReference, Result, RuntimeType};

const POLL_INTERVAL: Duration = Duration::from_millis(500);
const WINDOWS_UNIX_EPOCH: i64 = 116_444_736_000_000_000;

#[derive(Clone)]
pub enum MediaState {
    Connecting,
    NoTrack,
    Unavailable,
    Active(Playback),
}

pub struct Media {
    state: Arc<Mutex<MediaState>>,
    actions: mpsc::Sender<Event>,
}

enum Event {
    Refresh,
    Control(Action),
    Stop,
}

#[derive(Clone)]
struct Wake {
    tx: mpsc::Sender<Event>,
    pending: Arc<AtomicBool>,
}

impl Wake {
    fn handler<T: RuntimeType + 'static, E: RuntimeType + 'static>(
        &self,
    ) -> TypedEventHandler<T, E> {
        let wake = self.clone();
        TypedEventHandler::new(move |_, _| {
            if !wake.pending.swap(true, Ordering::Relaxed) {
                let _ = wake.tx.send(Event::Refresh);
            }
            Ok(())
        })
    }
}

#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Previous,
    PlayPause,
    Next,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Controls {
    pub previous: bool,
    pub play_pause: bool,
    pub next: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Cover {
    pub bgra: Vec<u8>,
    pub dominant: Option<u32>,
}

impl Cover {
    pub const SIZE: u32 = 96;
}

#[derive(Clone)]
struct Sample {
    track: Track,
    position: Option<Duration>,
    duration: Option<Duration>,
    updated_at: i64,
    playing: bool,
    rate: f64,
}

impl Sample {
    fn same_timeline(&self, other: &Self) -> bool {
        self.updated_at == other.updated_at
            && self.position == other.position
            && self.duration == other.duration
    }
}

#[derive(Clone)]
pub struct Playback {
    sample: Sample,
    position: Option<Duration>,
    sampled_at: Instant,
    pub controls: Controls,
    pub cover: Option<Arc<Cover>>,
}

impl Playback {
    pub fn track(&self) -> &Track {
        &self.sample.track
    }

    pub fn playing(&self) -> bool {
        self.sample.playing
    }

    pub fn duration(&self) -> Option<Duration> {
        self.position.and(self.sample.duration)
    }

    pub fn position_at(&self, now: Instant) -> Option<Duration> {
        let mut position = self.position?;
        if self.sample.playing {
            position += now
                .saturating_duration_since(self.sampled_at)
                .mul_f64(self.sample.rate);
        }
        Some(self.duration().map_or(position, |end| position.min(end)))
    }
}

#[derive(Default)]
struct PlaybackClock {
    last: Option<Playback>,
}

impl PlaybackClock {
    fn update(&mut self, sample: Sample, now: Instant, wall_ticks: i64) -> Playback {
        let (position, sampled_at) = match &self.last {
            Some(last) if sample.same_timeline(&last.sample) => {
                if sample.track != last.sample.track {
                    // Spotify can publish the new title before its timeline.
                    (None, now)
                } else if sample.playing != last.sample.playing || sample.rate != last.sample.rate {
                    (last.position_at(now), now)
                } else {
                    (last.position, last.sampled_at)
                }
            }
            Some(last) if sample.updated_at == last.sample.updated_at => (sample.position, now),
            _ => {
                let age = if sample.playing
                    && (WINDOWS_UNIX_EPOCH..wall_ticks).contains(&sample.updated_at)
                {
                    duration_from_ticks(wall_ticks - sample.updated_at).mul_f64(sample.rate)
                } else {
                    Duration::ZERO
                };
                (sample.position.map(|position| position + age), now)
            }
        };

        let playback = Playback {
            sample,
            position,
            sampled_at,
            controls: Controls::default(),
            cover: None,
        };
        self.last = Some(playback.clone());
        playback
    }
}

impl Media {
    pub fn start() -> io::Result<Self> {
        let state = Arc::new(Mutex::new(MediaState::Connecting));
        let worker_state = Arc::clone(&state);
        let (actions, inbox) = mpsc::channel();
        let wake = Wake {
            tx: actions.clone(),
            pending: Arc::new(AtomicBool::new(false)),
        };
        thread::Builder::new()
            .name("Kilasify media".into())
            .spawn(move || {
                if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok() {
                    poll_spotify(&worker_state, inbox, wake);
                    unsafe { RoUninitialize() };
                } else {
                    *worker_state.lock().unwrap() = MediaState::Unavailable;
                }
            })?;
        Ok(Self { state, actions })
    }

    pub fn read(&self) -> MediaState {
        self.state.lock().unwrap().clone()
    }

    pub fn send(&self, action: Action) {
        let _ = self.actions.send(Event::Control(action));
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.actions.send(Event::Stop);
    }
}

fn poll_spotify(state: &Mutex<MediaState>, actions: mpsc::Receiver<Event>, wake: Wake) {
    let mut connection = None;
    let mut clock = PlaybackClock::default();
    let mut cover_rx = None;
    let mut cover = None;
    let mut cover_retry = Instant::now();

    loop {
        let next = match read_sample(&mut connection, &wake) {
            Ok(Some((sample, controls, properties))) => {
                let now = Instant::now();
                if clock
                    .last
                    .as_ref()
                    .is_none_or(|last| last.track() != &sample.track)
                {
                    cover = None;
                    cover_rx = None;
                    cover_retry = now;
                }
                if let Some(rx) = &cover_rx {
                    match mpsc::Receiver::<Option<Cover>>::try_recv(rx) {
                        Ok(result) => {
                            cover = result.map(Arc::new);
                            cover_rx = None;
                        }
                        Err(mpsc::TryRecvError::Disconnected) => cover_rx = None,
                        Err(mpsc::TryRecvError::Empty) => {}
                    }
                }
                if cover.is_none() && cover_rx.is_none() && now >= cover_retry {
                    cover_retry = now + Duration::from_secs(5);
                    cover_rx = properties.Thumbnail().ok().and_then(start_cover);
                }
                let mut playback = clock.update(sample, now, wall_ticks());
                playback.controls = controls;
                playback.cover = cover.clone();
                MediaState::Active(playback)
            }
            Ok(None) => {
                clock.last = None;
                MediaState::NoTrack
            }
            Err(_) => {
                connection = None;
                clock.last = None;
                MediaState::Unavailable
            }
        };
        *state.lock().unwrap() = next;
        match actions.recv_timeout(POLL_INTERVAL) {
            Ok(Event::Refresh) => wake.pending.store(false, Ordering::Relaxed),
            Ok(Event::Control(action)) => {
                if let Some(connection) = &connection
                    && let Ok(Some(session)) = spotify_session(&connection.manager)
                {
                    let _ = send_action(&session, action);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(Event::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

struct Connection {
    manager: SessionManager,
    sessions_changed: Option<i64>,
    current_changed: Option<i64>,
    listening: Option<SessionEvents>,
}

impl Connection {
    fn open(wake: &Wake) -> Result<Self> {
        let manager = SessionManager::RequestAsync()?.join()?;
        let sessions_changed = manager.SessionsChanged(&wake.handler()).ok();
        let current_changed = manager.CurrentSessionChanged(&wake.handler()).ok();
        Ok(Self {
            manager,
            sessions_changed,
            current_changed,
            listening: None,
        })
    }

    fn spotify(&mut self, wake: &Wake) -> Result<Option<Session>> {
        let session = spotify_session(&self.manager)?;
        if session.as_ref() != self.listening.as_ref().map(|events| &events.session) {
            self.listening = session.as_ref().map(|session| SessionEvents {
                session: session.clone(),
                timeline: session.TimelinePropertiesChanged(&wake.handler()).ok(),
                playback: session.PlaybackInfoChanged(&wake.handler()).ok(),
                media: session.MediaPropertiesChanged(&wake.handler()).ok(),
            });
        }
        Ok(session)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(token) = self.sessions_changed {
            let _ = self.manager.RemoveSessionsChanged(token);
        }
        if let Some(token) = self.current_changed {
            let _ = self.manager.RemoveCurrentSessionChanged(token);
        }
    }
}

struct SessionEvents {
    session: Session,
    timeline: Option<i64>,
    playback: Option<i64>,
    media: Option<i64>,
}

impl Drop for SessionEvents {
    fn drop(&mut self) {
        if let Some(token) = self.timeline {
            let _ = self.session.RemoveTimelinePropertiesChanged(token);
        }
        if let Some(token) = self.playback {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
        if let Some(token) = self.media {
            let _ = self.session.RemoveMediaPropertiesChanged(token);
        }
    }
}

fn send_action(session: &Session, action: Action) -> Result<bool> {
    match action {
        Action::Previous => session.TrySkipPreviousAsync()?.join(),
        Action::Next => session.TrySkipNextAsync()?.join(),
        Action::PlayPause => {
            let info = session.GetPlaybackInfo()?;
            if info.Controls()?.IsPlayPauseToggleEnabled()? {
                session.TryTogglePlayPauseAsync()?.join()
            } else if info.PlaybackStatus()? == PlaybackStatus::Playing {
                session.TryPauseAsync()?.join()
            } else {
                session.TryPlayAsync()?.join()
            }
        }
    }
}

fn read_sample(
    connection: &mut Option<Connection>,
    wake: &Wake,
) -> Result<Option<(Sample, Controls, MediaProperties)>> {
    let connection = match connection {
        Some(connection) => connection,
        None => connection.insert(Connection::open(wake)?),
    };
    let Some(session) = connection.spotify(wake)? else {
        return Ok(None);
    };

    let media = session.TryGetMediaPropertiesAsync()?.join()?;
    let title = media.Title()?.to_string();
    let title = title.trim();
    if title.is_empty() {
        return Ok(None);
    }

    let info = session.GetPlaybackInfo()?;
    let (start, end, position, updated_at) = session
        .GetTimelineProperties()
        .and_then(|timeline| {
            Ok((
                timeline.StartTime()?.Duration,
                timeline.EndTime()?.Duration,
                timeline.Position()?.Duration,
                timeline.LastUpdatedTime()?.UniversalTime,
            ))
        })
        .unwrap_or_default();
    let length = end.saturating_sub(start);
    let position = position.saturating_sub(start);
    let rate = info.PlaybackRate().and_then(|rate| rate.Value()).ok();
    let playing = info.PlaybackStatus()? == PlaybackStatus::Playing;
    let controls = info.Controls()?;
    let capabilities = Controls {
        previous: controls.IsPreviousEnabled()?,
        next: controls.IsNextEnabled()?,
        play_pause: controls.IsPlayPauseToggleEnabled()?
            || if playing {
                controls.IsPauseEnabled()?
            } else {
                controls.IsPlayEnabled()?
            },
    };

    let sample = Sample {
        track: Track {
            title: title.to_owned(),
            artist: media.Artist()?.to_string().trim().into(),
            album: media.AlbumTitle()?.to_string().trim().into(),
        },
        position: (length > 0 || position > 0).then(|| duration_from_ticks(position)),
        duration: (length > 0).then(|| duration_from_ticks(length)),
        updated_at,
        playing,
        rate: rate
            .filter(|&rate| rate > 0.0 && rate <= 16.0)
            .unwrap_or(1.0),
    };
    Ok(Some((sample, capabilities, media)))
}

fn start_cover(reference: IRandomAccessStreamReference) -> Option<mpsc::Receiver<Option<Cover>>> {
    let (tx, rx) = mpsc::channel();
    let reference = AgileReference::new(&reference).ok()?;
    thread::Builder::new()
        .name("Kilasify sampul".into())
        .spawn(move || {
            if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok() {
                let _ = tx.send(reference.resolve().ok().and_then(read_cover));
                unsafe { RoUninitialize() };
            }
        })
        .ok()?;
    Some(rx)
}

fn read_cover(reference: IRandomAccessStreamReference) -> Option<Cover> {
    let stream = reference.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 8 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    let count = reader.LoadAsync(size as u32).ok()?.join().ok()?;
    let mut bytes = vec![0; count as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let mut image = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    image.limits(limits);
    let mut bgra = image
        .decode()
        .ok()?
        .resize_to_fill(
            Cover::SIZE,
            Cover::SIZE,
            image::imageops::FilterType::Triangle,
        )
        .into_rgba8()
        .into_raw();
    let dominant = dominant_color(bgra.as_chunks::<4>().0);
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        for channel in 0..3 {
            pixel[channel] = (u16::from(pixel[channel]) * u16::from(pixel[3]) / 255) as u8;
        }
    }
    Some(Cover { bgra, dominant })
}

fn dominant_color(pixels: &[[u8; 4]]) -> Option<u32> {
    let mut buckets = [(0u32, [0u32; 3]); 512];
    for &[red, green, blue, alpha] in pixels {
        if alpha < 128 {
            continue;
        }
        let index =
            (usize::from(red >> 5) << 6) | (usize::from(green >> 5) << 3) | usize::from(blue >> 5);
        let weight = u32::from(alpha);
        let (count, sum) = &mut buckets[index];
        *count += weight;
        for (total, channel) in sum.iter_mut().zip([red, green, blue]) {
            *total += weight * u32::from(channel);
        }
    }
    let total: u32 = buckets.iter().map(|(count, _)| count).sum();
    let (count, [red, green, blue]) =
        buckets
            .into_iter()
            .max_by_key(|&(count, [red, green, blue])| {
                let peak = red.max(green).max(blue);
                let chroma = peak - red.min(green).min(blue);
                // Give a sizable colored area priority over a black or white border.
                let colored_area =
                    count >= total.div_ceil(32) && peak >= count * 60 && chroma >= count * 34;
                (colored_area, count * 2 + chroma / 255)
            })?;
    (count != 0).then(|| (red / count) << 16 | (green / count) << 8 | (blue / count))
}

fn spotify_session(manager: &SessionManager) -> Result<Option<Session>> {
    if let Some(session) = manager.GetCurrentSession().ok().filter(is_spotify) {
        return Ok(Some(session));
    }
    Ok(manager.GetSessions()?.into_iter().find(is_spotify))
}

fn is_spotify(session: &Session) -> bool {
    session.SourceAppUserModelId().is_ok_and(|id| {
        let id = id.to_string().to_ascii_lowercase();
        id == "spotify" || id.starts_with("spotifyab.") || id.ends_with("spotify.exe")
    })
}

fn duration_from_ticks(ticks: i64) -> Duration {
    let ticks = ticks.max(0) as u64;
    Duration::new(ticks / 10_000_000, (ticks % 10_000_000) as u32 * 100)
}

fn wall_ticks() -> i64 {
    let since_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    WINDOWS_UNIX_EPOCH
        .saturating_add(i64::try_from(since_unix.as_nanos() / 100).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dominant_artwork_color_groups_nearby_shades_and_ignores_transparency() {
        let pixels = [
            [164, 50, 20, 255],
            [184, 54, 24, 255],
            [174, 52, 22, 255],
            [17, 90, 236, 255],
            [17, 90, 236, 255],
            [17, 90, 236, 0],
        ];
        assert_eq!(dominant_color(&pixels), Some(0xAE3416));
        assert_eq!(dominant_color(&[[255, 0, 0, 0]]), None);
        let mut dark_cover = vec![[12, 12, 12, 255]; 30];
        dark_cover.extend([[172, 108, 28, 255]; 3]);
        assert_eq!(dominant_color(&dark_cover), Some(0xAC6C1C));
    }

    fn seconds(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    fn sample() -> Sample {
        Sample {
            track: Track {
                title: "Lagu pertama".into(),
                ..Track::default()
            },
            position: Some(seconds(10)),
            duration: Some(seconds(180)),
            updated_at: WINDOWS_UNIX_EPOCH,
            playing: true,
            rate: 1.0,
        }
    }

    #[test]
    fn progress_uses_timeline_age_and_holds_on_pause_and_resume() {
        let mut clock = PlaybackClock::default();
        let start = Instant::now();
        let wall = WINDOWS_UNIX_EPOCH + 20_000_000;
        let mut reported = sample();
        let playing = clock.update(reported.clone(), start, wall);
        assert_eq!(playing.position_at(start + seconds(1)), Some(seconds(13)));

        reported.playing = false;
        let paused = clock.update(reported.clone(), start + seconds(2), wall + 20_000_000);
        assert_eq!(paused.position_at(start + seconds(5)), Some(seconds(14)));

        reported.playing = true;
        let resumed = clock.update(reported, start + seconds(6), wall + 60_000_000);
        assert_eq!(resumed.position_at(start + seconds(7)), Some(seconds(15)));
    }

    #[test]
    fn seek_applies_even_when_spotify_reuses_the_timestamp() {
        let mut clock = PlaybackClock::default();
        let start = Instant::now();
        let wall = WINDOWS_UNIX_EPOCH + 20_000_000;
        let mut reported = sample();
        clock.update(reported.clone(), start, wall);

        reported.position = Some(seconds(90));
        let jumped = clock.update(reported, start + seconds(1), wall + 10_000_000);
        assert_eq!(jumped.position_at(start + seconds(1)), Some(seconds(90)));
        assert_eq!(jumped.position_at(start + seconds(100)), Some(seconds(180)));
    }

    #[test]
    fn a_new_title_waits_for_its_own_timeline() {
        let mut clock = PlaybackClock::default();
        let now = Instant::now();
        let mut reported = sample();
        clock.update(reported.clone(), now, WINDOWS_UNIX_EPOCH);

        reported.track.title = "Lagu kedua".into();
        let changed = clock.update(reported.clone(), now, WINDOWS_UNIX_EPOCH);
        assert_eq!(changed.track().title, "Lagu kedua");
        assert_eq!(changed.position_at(now), None);
        assert_eq!(changed.duration(), None);

        reported.position = Some(Duration::ZERO);
        let reset = clock.update(reported, now, WINDOWS_UNIX_EPOCH);
        assert_eq!(reset.position_at(now), Some(Duration::ZERO));
    }
}
