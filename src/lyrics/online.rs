use super::TimedLyrics;
use crate::media::{Playback, Track};
use serde::Deserialize;
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};
use unicode_normalization::UnicodeNormalization;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

#[derive(Clone, Eq, Hash, PartialEq)]
pub struct Query {
    track: Track,
    duration: Option<u32>,
}

impl Query {
    pub fn from_playback(playback: &Playback) -> Option<Self> {
        let duration = playback
            .duration()
            .map(|duration| duration.as_secs_f64().round() as u32)
            .filter(|duration| (1..=3600).contains(duration));
        (!playback.track().artist.is_empty()).then(|| Self {
            track: playback.track().clone(),
            duration,
        })
    }
}

pub enum OnlineLyrics {
    Timed(TimedLyrics),
    Plain(String),
    Instrumental,
}

#[derive(Clone)]
pub enum Status {
    Idle,
    Searching,
    Found(Arc<OnlineLyrics>),
    Missing,
    Offline,
    Delayed,
}

struct LookupResult {
    query: Query,
    status: Status,
    expires: Instant,
}

pub struct Lookup {
    tx: mpsc::Sender<Option<Query>>,
    rx: mpsc::Receiver<LookupResult>,
    current: Option<Query>,
    expires: Option<Instant>,
    pub status: Status,
}

impl Lookup {
    pub fn start() -> io::Result<Self> {
        let (tx, requests) = mpsc::channel();
        let (results, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("Kilasify lirik".into())
            .spawn(move || worker(requests, results))?;
        Ok(Self {
            tx,
            rx,
            current: None,
            expires: None,
            status: Status::Idle,
        })
    }

    pub fn update(&mut self, query: Option<Query>, now: Instant) {
        for result in self.rx.try_iter() {
            if Some(&result.query) == query.as_ref() {
                self.status = result.status;
                self.expires = Some(result.expires);
            }
        }
        if self.current == query && self.expires.is_none_or(|expires| now < expires) {
            return;
        }
        self.current = query.clone();
        self.expires = None;
        self.status = if query.is_some() {
            Status::Searching
        } else {
            Status::Idle
        };
        if self.tx.send(query).is_err() {
            self.status = Status::Offline;
        }
    }
}

fn worker(requests: mpsc::Receiver<Option<Query>>, results: mpsc::Sender<LookupResult>) {
    let mut client = Client::new();
    let mut cache = HashMap::<Query, (Instant, Status)>::new();
    while let Ok(mut query) = requests.recv() {
        while let Ok(next) = requests.recv_timeout(Duration::from_millis(400)) {
            query = next;
        }
        let Some(query) = query else { continue };
        let now = Instant::now();
        let (expires, status) =
            if let Some(cached) = cache.get(&query).filter(|(expires, _)| now < *expires) {
                cached.clone()
            } else {
                match client.find(&query) {
                    Ok(record) => {
                        let expires = Instant::now()
                            + Duration::from_secs(if record.is_some() {
                                8 * 60 * 60
                            } else {
                                5 * 60
                            });
                        let status = record
                            .map_or(Status::Missing, |lyrics| Status::Found(Arc::new(lyrics)));
                        if cache.len() >= 128
                            && let Some(key) = cache
                                .iter()
                                .min_by_key(|(_, value)| value.0)
                                .map(|(key, _)| key.clone())
                        {
                            cache.remove(&key);
                        }
                        cache.insert(query.clone(), (expires, status.clone()));
                        (expires, status)
                    }
                    Err(FetchError::Delayed(retry)) => (retry, Status::Delayed),
                    Err(FetchError::Offline) => {
                        (Instant::now() + Duration::from_secs(45), Status::Offline)
                    }
                }
            };
        if results
            .send(LookupResult {
                query,
                status,
                expires,
            })
            .is_err()
        {
            break;
        }
    }
}

struct Client {
    agent: Agent,
    user_agent: String,
    next_request: Instant,
    retry_at: Instant,
}

enum FetchError {
    Delayed(Instant),
    Offline,
}

impl Client {
    fn new() -> Self {
        let config = Agent::config_builder()
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::NativeTls)
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .timeout_global(Some(Duration::from_secs(8)))
            .http_status_as_error(false)
            .max_redirects(0)
            .build();
        let mut user_agent = concat!("Kilasify/", env!("CARGO_PKG_VERSION")).to_owned();
        if let Some(contact) = option_env!("KILASIFY_LRCLIB_CONTACT")
            .map(str::trim)
            .filter(|contact| !contact.is_empty())
        {
            user_agent.push_str(&format!(" (+{contact})"));
        }
        Self {
            agent: config.into(),
            user_agent,
            next_request: Instant::now(),
            retry_at: Instant::now(),
        }
    }

    fn find(&mut self, query: &Query) -> Result<Option<OnlineLyrics>, FetchError> {
        let mut exact = None;
        let params = [
            ("track_name", query.track.title.as_str()),
            ("artist_name", query.track.artist.as_str()),
        ];
        if query.duration.is_some() || !query.track.album.is_empty() {
            let mut signature = Vec::from(params);
            let duration = query.duration.map(|value| value.to_string());
            if let Some(duration) = &duration {
                signature.push(("duration", duration));
            }
            if !query.track.album.is_empty() {
                signature.push(("album_name", &query.track.album));
            }
            let record: Option<Record> = self.fetch("https://lrclib.net/api/get", &signature)?;
            exact = record.and_then(|record| match_records(vec![record], query));
            if matches!(
                exact,
                Some(OnlineLyrics::Timed(_) | OnlineLyrics::Instrumental)
            ) {
                return Ok(exact);
            }
        }
        let records: Option<Vec<Record>> = self.fetch("https://lrclib.net/api/search", &params)?;
        let candidate = records.and_then(|records| match_records(records, query));
        Ok(if matches!(candidate, Some(OnlineLyrics::Timed(_))) {
            candidate
        } else {
            exact.or(candidate)
        })
    }

    fn fetch<T: serde::de::DeserializeOwned>(
        &mut self,
        url: &str,
        params: &[(&str, &str)],
    ) -> Result<Option<T>, FetchError> {
        let now = Instant::now();
        if self.retry_at > now {
            return Err(FetchError::Delayed(self.retry_at));
        }
        std::thread::sleep(self.next_request.saturating_duration_since(now));
        let response = self
            .agent
            .get(url)
            .query_pairs(params.iter().copied())
            .header("User-Agent", self.user_agent.as_str())
            .header("Accept", "application/json")
            .call();
        self.next_request = Instant::now() + Duration::from_millis(450);
        let mut response = response.map_err(|_| FetchError::Offline)?;
        match response.status().as_u16() {
            404 => return Ok(None),
            429 | 503 => {
                let retry = response
                    .headers()
                    .get("retry-after")
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| {
                        value
                            .parse::<u64>()
                            .ok()
                            .map(Duration::from_secs)
                            .or_else(|| {
                                httpdate::parse_http_date(value)
                                    .ok()?
                                    .duration_since(SystemTime::now())
                                    .ok()
                            })
                    })
                    .unwrap_or(Duration::from_secs(45));
                self.retry_at =
                    Instant::now() + retry.clamp(Duration::from_secs(1), Duration::from_hours(24));
                return Err(FetchError::Delayed(self.retry_at));
            }
            200..=299 => {}
            _ => return Err(FetchError::Offline),
        }
        let json = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.split(';').next() == Some("application/json"));
        if !json {
            return Err(FetchError::Offline);
        }
        response
            .body_mut()
            .with_config()
            .limit(2 * 1024 * 1024)
            .read_json()
            .map(Some)
            .map_err(|_| FetchError::Offline)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    track_name: Option<String>,
    artist_name: Option<String>,
    album_name: Option<String>,
    duration: Option<f64>,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
    lyricsfile: Option<String>,
    has_word_sync: Option<bool>,
    instrumental: Option<bool>,
}

fn match_records(mut records: Vec<Record>, query: &Query) -> Option<OnlineLyrics> {
    let album_matches =
        |record: &Record| same_name(record.album_name.as_deref(), &query.track.album);
    records.retain(|record| {
        same_name(record.track_name.as_deref(), &query.track.title)
            && same_name(record.artist_name.as_deref(), &query.track.artist)
    });
    if let Some(duration) = query.duration {
        let difference = |record: &Record| {
            (record.duration.unwrap_or(f64::INFINITY) - f64::from(duration)).abs()
        };
        records.retain(|record| difference(record) <= 2.5);
        records.sort_by(|a, b| {
            album_matches(b)
                .cmp(&album_matches(a))
                .then_with(|| difference(a).total_cmp(&difference(b)))
        });
    } else if !query.track.album.is_empty() {
        records.retain(album_matches);
    } else if records.len() != 1 {
        return None;
    }

    let mut fallback = None;
    for record in records {
        let synced = record.synced_lyrics.as_deref().unwrap_or_default();
        if (record.has_word_sync == Some(true) || synced.trim().is_empty())
            && let Some(timed) = record.lyricsfile.as_deref().and_then(super::structured)
        {
            return Some(OnlineLyrics::Timed(timed));
        }
        if let Some(timed) = super::lrc(synced) {
            return Some(OnlineLyrics::Timed(timed));
        }
        if fallback.is_none() {
            fallback = if let Some(plain) = record
                .plain_lyrics
                .as_deref()
                .map(str::trim)
                .filter(|plain| !plain.is_empty())
            {
                Some(OnlineLyrics::Plain(plain.into()))
            } else if record.instrumental == Some(true) {
                Some(OnlineLyrics::Instrumental)
            } else {
                None
            };
        }
    }
    fallback
}

fn same_name(left: Option<&str>, right: &str) -> bool {
    left.is_some_and(|left| {
        left.trim()
            .nfc()
            .flat_map(char::to_lowercase)
            .eq(right.trim().nfc().flat_map(char::to_lowercase))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_correct_release_and_prefers_timed_lyrics() {
        let query = Query {
            track: Track {
                title: "A & B + C".into(),
                artist: "José".into(),
                album: "Studio".into(),
            },
            duration: Some(220),
        };
        let records = serde_json::from_str(r#"[
          {"trackName":"A & B + C","artistName":"José","albumName":"Studio","duration":224,"syncedLyrics":"[00:05]Versi lain"},
          {"trackName":"a & b + c","artistName":"Jose\u0301","albumName":"Studio","duration":220,"plainLyrics":"Lirik biasa"},
          {"trackName":"A & B + C","artistName":"José","albumName":"Studio","duration":221,"syncedLyrics":"[00:05]Versi tepat"}
        ]"#).unwrap();
        let Some(OnlineLyrics::Timed(lyrics)) = match_records(records, &query) else {
            panic!("expected synced lyrics")
        };
        assert_eq!(lyrics.text, "Versi tepat");
    }
}
