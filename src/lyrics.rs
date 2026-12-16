pub mod online;

use regex::Regex;
use serde::Deserialize;
use std::sync::LazyLock;

static TIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*\[([0-9]{1,5}):([0-5][0-9])(?:[.:]([0-9]{1,3}))?\]").unwrap()
});
static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<([0-9]{1,5}):([0-5][0-9])(?:[.:]([0-9]{1,3}))?>").unwrap());
static OFFSET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\[offset:\s*([+-]?[0-9]+)\s*\]$").unwrap());
static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\S+\s*|\s+").unwrap());

#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    pub start: i64,
    pub end: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    start: i64,
    end: Option<i64>,
    words: Vec<Word>,
}

#[derive(Debug)]
pub struct Cue {
    pub start: i64,
    pub lines: Vec<Line>,
    pub text: String,
    end: Option<i64>,
}

#[derive(Default)]
pub struct Frame<'a> {
    pub current: Option<&'a Cue>,
    pub next: Option<&'a Cue>,
    pub boundary: Option<i64>,
}

#[derive(Debug)]
pub struct TimedLyrics {
    cues: Vec<Cue>,
    text_indices: Vec<usize>,
    pub text: String,
}

impl TimedLyrics {
    fn from_lines(mut lines: Vec<Line>) -> Option<Self> {
        if !lines.iter().any(|line| !line.text.is_empty()) {
            return None;
        }

        lines.sort_by_key(|line| line.start);
        let mut cues = Vec::new();
        for group in lines.chunk_by(|a, b| a.start == b.start) {
            let mut lines = Vec::<Line>::new();
            for line in group {
                if !line.text.is_empty() && !lines.iter().any(|seen| seen.text == line.text) {
                    lines.push(line.clone());
                }
            }
            let end = if lines.iter().all(|line| line.end.is_some()) {
                lines.iter().filter_map(|line| line.end).max()
            } else {
                None
            };
            let text = lines
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            cues.push(Cue {
                start: group[0].start,
                lines,
                text,
                end,
            });
        }
        let text_indices = cues
            .iter()
            .enumerate()
            .filter_map(|(index, cue)| (!cue.text.is_empty()).then_some(index))
            .collect();
        let text = cues
            .iter()
            .map(|cue| cue.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        Some(Self {
            cues,
            text_indices,
            text,
        })
    }

    pub fn at(&self, position: i64) -> Frame<'_> {
        let boundary_index = self.cues.partition_point(|cue| cue.start <= position);
        let next_text = self
            .text_indices
            .partition_point(|&index| self.cues[index].start <= position);
        let next = self
            .text_indices
            .get(next_text)
            .map(|&index| &self.cues[index]);
        let boundary = self.cues.get(boundary_index).map(|cue| cue.start);
        let current = boundary_index
            .checked_sub(1)
            .and_then(|index| self.cues.get(index));
        if let Some(current) =
            current.filter(|cue| !cue.text.is_empty() && cue.end.is_none_or(|end| position < end))
        {
            return Frame {
                current: Some(current),
                next,
                boundary,
            };
        }

        if let Some(next_cue) = next.filter(|cue| cue.start - position <= 200)
            && let Some(previous) = next_text
                .checked_sub(1)
                .and_then(|index| self.text_indices.get(index))
            && let Some(marker) = self.cues.get(previous + 1)
        {
            let previous = &self.cues[*previous];
            let end = previous.end.unwrap_or(marker.start).min(marker.start);
            if next_cue.start - end <= 200 {
                return Frame {
                    current: Some(previous),
                    next,
                    boundary: Some(marker.start),
                };
            }
        }
        Frame {
            next,
            ..Frame::default()
        }
    }
}

impl Line {
    pub fn parts(&self, boundary: Option<i64>, duration: Option<i64>) -> Vec<Word> {
        let estimated = self.start + if boundary.is_some() { 8000 } else { 4000 };
        let end = self.end.unwrap_or_else(|| {
            estimated
                .min(boundary.unwrap_or(i64::MAX))
                .min(duration.unwrap_or(i64::MAX))
                .max(self.start)
        });
        if !self.words.is_empty() {
            return self
                .words
                .iter()
                .enumerate()
                .map(|(index, word)| {
                    let mut word = word.clone();
                    word.end = Some(
                        word.end
                            .unwrap_or_else(|| {
                                self.words.get(index + 1).map_or(end, |next| next.start)
                            })
                            .max(word.start),
                    );
                    word
                })
                .collect();
        }

        let parts: Vec<_> = PART
            .find_iter(&self.text)
            .map(|part| {
                let text = part.as_str();
                (text, text.trim().encode_utf16().count().max(1) as i64)
            })
            .collect();
        let total: i64 = parts.iter().map(|(_, weight)| *weight).sum();
        let mut elapsed = 0;
        parts
            .into_iter()
            .map(|(text, weight)| {
                let start = self.start + (end - self.start) * elapsed / total;
                elapsed += weight;
                let word_end = self.start + (end - self.start) * elapsed / total;
                Word {
                    text: text.into(),
                    start,
                    end: Some(word_end),
                }
            })
            .collect()
    }
}

pub fn lrc(content: &str) -> Option<TimedLyrics> {
    let mut lines = Vec::new();
    let mut offset = 0;
    for mut line in content.lines().map(str::trim) {
        if let Some(tag) = OFFSET
            .captures(line)
            .and_then(|tag| tag[1].parse::<i32>().ok())
        {
            offset = i64::from(tag);
            continue;
        }
        let mut times = Vec::new();
        while let Some(tag) = TIME.captures(line) {
            times.push(read_time(&tag));
            line = &line[tag.get(0).unwrap().end()..];
        }
        let Some(first) = times.first().copied() else {
            continue;
        };
        let parsed = lrc_line(line.trim(), first);
        lines.extend(
            times
                .into_iter()
                .map(|time| shift(parsed.clone(), time - first)),
        );
    }
    TimedLyrics::from_lines(lines.into_iter().map(|line| shift(line, -offset)).collect())
}

fn lrc_line(text: &str, start: i64) -> Line {
    let tags: Vec<_> = WORD
        .captures_iter(text)
        .map(|tag| (tag.get(0).unwrap().range(), read_time(&tag)))
        .collect();
    let mut words = Vec::new();
    let Some((first, first_time)) = tags.first() else {
        return Line {
            text: text.into(),
            start,
            end: None,
            words,
        };
    };

    if first.start > 0 {
        words.push(Word {
            text: text[..first.start].into(),
            start,
            end: Some(*first_time),
        });
    }
    for (index, (tag, at)) in tags.iter().enumerate() {
        let next = tags.get(index + 1);
        let to = next.map_or(text.len(), |(range, _)| range.start);
        if to > tag.end {
            words.push(Word {
                text: text[tag.end..to].into(),
                start: *at,
                end: next.map(|(_, at)| *at),
            });
        }
    }
    let text_content = words
        .iter()
        .map(|word| word.text.as_str())
        .collect::<String>();
    let end = tags
        .last()
        .and_then(|(tag, at)| (tag.end == text.len() && *at > start).then_some(*at));
    Line {
        text: text_content.trim().into(),
        start,
        end,
        words,
    }
}

fn shift(mut line: Line, amount: i64) -> Line {
    line.start += amount;
    line.end = line.end.map(|end| end + amount);
    for word in &mut line.words {
        word.start += amount;
        word.end = word.end.map(|end| end + amount);
    }
    line
}

fn read_time(tag: &regex::Captures<'_>) -> i64 {
    let minutes = tag[1].parse::<i64>().unwrap();
    let seconds = tag[2].parse::<i64>().unwrap();
    let fraction = tag.get(3).map_or(0, |value| {
        value.as_str().parse::<i64>().unwrap() * 10_i64.pow(3 - value.len() as u32)
    });
    minutes * 60_000 + seconds * 1000 + fraction
}

#[derive(Deserialize)]
struct Document {
    version: String,
    lines: Vec<Option<YamlLine>>,
}

#[derive(Deserialize)]
struct YamlLine {
    text: Option<String>,
    start_ms: Option<i32>,
    end_ms: Option<i32>,
    #[serde(default)]
    words: Option<Vec<Option<YamlLine>>>,
}

impl YamlLine {
    fn word(&self) -> Option<Word> {
        let start = i64::from(self.start_ms.filter(|&ms| ms >= 0)?);
        let end = self.end_ms.map(i64::from).filter(|&end| end >= start);
        Some(Word {
            text: self.text.clone()?,
            start,
            end,
        })
    }
}

pub fn structured(content: &str) -> Option<TimedLyrics> {
    let document: Document = serde_yaml_ng::from_str(content).ok()?;
    if document.version != "1.0" {
        return None;
    }
    let lines = document
        .lines
        .into_iter()
        .flatten()
        .filter_map(|line| {
            let Word { text, start, end } = line.word()?;
            let words: Vec<_> = line
                .words
                .and_then(|words| words.into_iter().map(|word| word?.word()).collect())
                .unwrap_or_default();
            let words = if words
                .iter()
                .map(|word| word.text.as_str())
                .collect::<String>()
                == text
            {
                words
            } else {
                Vec::new()
            };
            Some(Line {
                text,
                start,
                end,
                words,
            })
        })
        .collect();
    TimedLyrics::from_lines(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_keeps_short_blanks_and_skips_them_in_preview() {
        let lyrics =
            lrc("[offset:+100]\n[00:01]Awal\n[00:02]\n[00:02.08]Lanjut\n[00:03]\n[00:05]Akhir")
                .unwrap();
        assert_eq!(lyrics.at(1800).next.unwrap().text, "Lanjut");
        assert_eq!(lyrics.at(1940).current.unwrap().text, "Awal");
        assert_eq!(lyrics.at(1980).current.unwrap().text, "Lanjut");
        assert!(lyrics.at(3100).current.is_none());
    }

    #[test]
    fn enhanced_and_structured_lyrics_keep_word_timing() {
        let lyrics = lrc("[00:01][00:06]<00:01>Lam<00:02>pu<00:03>").unwrap();
        let line = &lyrics.at(6500).current.unwrap().lines[0];
        assert_eq!(line.parts(None, None)[1].start, 7000);
        assert!(lyrics.at(8000).current.is_none());
        let yaml = "version: '1.0'\nlines:\n  - start_ms: 100\n    text: Halo\n    words:\n      - {start_ms: 150, end_ms: 250, text: Halo}\n";
        let parsed = structured(yaml).unwrap();
        let words = parsed.at(160).current.unwrap().lines[0].parts(None, None);
        assert_eq!((words[0].start, words[0].end), (150, Some(250)));
    }
}
