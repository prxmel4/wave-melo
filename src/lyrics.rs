//! Lyrics retrieval from the keyless LRCLIB service.
//!
//! The client is built once at startup with a shared connection pool and a
//! short timeout so a sluggish upstream never blocks a slash-command reply.
//! Parsing and chunking are pure functions so they stay fully deterministic
//! and easy to test.

use std::time::Duration;

use reqwest::StatusCode;
use serde_json::Value;

/// User-Agent advertised to LRCLIB (the service asks clients to identify
/// themselves; this value contains no user or host information).
pub const USER_AGENT: &str = concat!("wavemelo/", env!("CARGO_PKG_VERSION"));

/// Base URL for the LRCLIB get-by-name endpoint.
pub const LRCLIB_GET_URL: &str = "https://lrclib.net/api/get";

/// HTTP timeout applied to every lyrics request.
pub const LYRICS_TIMEOUT: Duration = Duration::from_secs(8);

/// Maximum characters per embed description.
///
/// Discord's hard limit is 4096 characters; we leave headroom for the title
/// and any footer we may attach.
pub const EMBED_DESCRIPTION_LIMIT: usize = 3900;

/// Maximum embeds that fit in a single Discord message.
pub const MAX_EMBEDS_PER_MESSAGE: usize = 10;

/// A parsed LRCLIB response ready for display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsRecord {
    pub track_name: String,
    pub artist_name: String,
    pub album_name: String,
    pub plain_lyrics: String,
    pub instrumental: bool,
}

/// Outcome of a single LRCLIB lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LyricsOutcome {
    /// Lyrics were found and parsed.
    Found(LyricsRecord),
    /// LRCLIB returned 404 for the requested track.
    NotFound,
    /// LRCLIB returned 429; the caller should back off.
    RateLimited,
}

/// Reusable reqwest client configured for LRCLIB access.
#[derive(Clone, Debug)]
pub struct LyricsClient {
    http: reqwest::Client,
}

impl LyricsClient {
    /// Build a new client. Fails only if the TLS backend cannot be
    /// initialized, which on supported platforms is a configuration error.
    pub fn new() -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(LYRICS_TIMEOUT)
            .build()?;
        Ok(Self { http })
    }

    /// Look up lyrics by track name and optional artist.
    ///
    /// An empty artist is permitted and simply omitted from the query.
    pub async fn fetch(
        &self,
        track: &str,
        artist: &str,
    ) -> Result<LyricsOutcome, crate::error::BotError> {
        let trimmed_track = track.trim();
        let trimmed_artist = artist.trim();
        if trimmed_track.is_empty() {
            return Err(crate::error::BotError::InvalidQuery(
                "lyrics query must include a track name".to_owned(),
            ));
        }

        let mut request = self
            .http
            .get(LRCLIB_GET_URL)
            .query(&[("track_name", trimmed_track)]);
        if !trimmed_artist.is_empty() {
            request = request.query(&[("artist_name", trimmed_artist)]);
        }

        let response = request
            .send()
            .await
            .map_err(|error| crate::error::BotError::Lyrics(error_message(&error)))?;

        let status = response.status();
        match status {
            StatusCode::OK => {
                let body: Value = response
                    .json()
                    .await
                    .map_err(|error| crate::error::BotError::Lyrics(error_message(&error)))?;
                parse_record(&body)
                    .map(LyricsOutcome::Found)
                    .ok_or_else(|| {
                        crate::error::BotError::Lyrics("invalid lyrics response".to_owned())
                    })
            }
            StatusCode::NOT_FOUND => Ok(LyricsOutcome::NotFound),
            StatusCode::TOO_MANY_REQUESTS => Ok(LyricsOutcome::RateLimited),
            _ => {
                // Non-2xx that is not a known graceful case.
                Err(crate::error::BotError::Lyrics(format!(
                    "lyrics service returned status {}",
                    status.as_u16()
                )))
            }
        }
    }
}

/// Build a stable user-facing error string from a reqwest failure.
fn error_message(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "lyrics request timed out".to_owned()
    } else if error.is_connect() {
        "could not reach the lyrics service".to_owned()
    } else if error.is_decode() {
        "lyrics response could not be decoded".to_owned()
    } else {
        "lyrics request failed".to_owned()
    }
}

/// Pure JSON parser for the LRCLIB `get` response shape.
///
/// Returns `None` if the essential fields (`trackName`, `plainLyrics` or
/// `syncedLyrics`) are missing or the wrong type. Instrumental tracks are
/// accepted but flagged so the command can display a short notice.
pub fn parse_record(value: &Value) -> Option<LyricsRecord> {
    let track_name = value.get("trackName")?.as_str()?.to_owned();
    let artist_name = value
        .get("artistName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let album_name = value
        .get("albumName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let instrumental = value
        .get("instrumental")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let plain = value
        .get("plainLyrics")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let synced = value
        .get("syncedLyrics")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);

    let lyrics = match (plain, synced) {
        (Some(text), _) if !text.trim().is_empty() => text,
        (_, Some(text)) if !text.trim().is_empty() => strip_sync_timestamps(&text),
        _ => {
            if instrumental {
                String::new()
            } else {
                return None;
            }
        }
    };

    Some(LyricsRecord {
        track_name,
        artist_name,
        album_name,
        plain_lyrics: lyrics,
        instrumental,
    })
}

/// Remove `[MM:SS.xx]` or `[MM:SS]` prefixes from every line of synced
/// lyrics, keeping the original language intact.
pub fn strip_sync_timestamps(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for line in text.split('\n') {
        let trimmed = line.trim_start();
        let rest = strip_sync_prefix(trimmed);
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(rest);
    }
    output
}

fn strip_sync_prefix(line: &str) -> &str {
    let bytes = line.as_bytes();
    if bytes.first() != Some(&b'[') {
        return line;
    }
    let Some(close) = bytes.iter().position(|b| *b == b']') else {
        return line;
    };
    // Only treat it as a timestamp if the bracketed content looks like
    // digits, colons and dots; keep things like "[Chorus]" intact.
    let inner = &bytes[1..close];
    if inner.is_empty()
        || !inner
            .iter()
            .all(|b| b.is_ascii_digit() || *b == b':' || *b == b'.')
    {
        return line;
    }
    let rest = &line[close + 1..];
    rest.trim_start()
}

/// Split lyrics into chunks that fit inside the embed description limit,
/// breaking on line boundaries whenever possible.
pub fn chunk_lyrics(text: &str, limit: usize) -> Vec<String> {
    let limit = limit.max(1);
    if text.is_empty() {
        return Vec::new();
    }

    let mut chunks = Vec::new();
    let mut current = String::new();

    for line in text.split('\n') {
        let addition = if current.is_empty() {
            line.to_owned()
        } else {
            format!("\n{line}")
        };

        if current.len() + addition.len() <= limit {
            current.push_str(&addition);
            continue;
        }

        if !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
        }

        if line.len() <= limit {
            current = line.to_owned();
            continue;
        }

        // Long line: split on character boundaries.
        for piece in split_long_line(line, limit) {
            chunks.push(piece);
        }
    }

    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn split_long_line(line: &str, limit: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut start = 0;
    while start < line.len() {
        let end = (start + limit).min(line.len());
        // Walk back to the nearest char boundary.
        let mut boundary = end;
        while boundary > start && !line.is_char_boundary(boundary) {
            boundary -= 1;
        }
        if boundary == start {
            // Single character is larger than the limit; force it through.
            let next = line[start..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(1);
            pieces.push(line[start..start + next].to_owned());
            start += next;
        } else {
            pieces.push(line[start..boundary].to_owned());
            start = boundary;
        }
    }
    pieces
}

/// Parse a user-supplied `/lyrics` argument into `(track, artist)`.
///
/// A leading `"artist - title"` separator is recognized; otherwise the whole
/// input is treated as the track name.
pub fn parse_query(input: &str) -> (String, String) {
    let trimmed = input.trim();
    if let Some((left, right)) = trimmed.split_once(" - ") {
        let artist = left.trim();
        let title = right.trim();
        if !artist.is_empty() && !title.is_empty() {
            return (title.to_owned(), artist.to_owned());
        }
    }
    (trimmed.to_owned(), String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_record() -> Value {
        json!({
            "id": 1,
            "trackName": "Bohemian Rhapsody",
            "artistName": "Queen",
            "albumName": "A Night at the Opera",
            "duration": 355,
            "instrumental": false,
            "plainLyrics": "Is this the real life?\nIs this just fantasy?",
            "syncedLyrics": "[00:00.15] Is this the real life?\n[00:07.13] Is this just fantasy?"
        })
    }

    #[test]
    fn parse_record_extracts_canonical_fields() {
        let record = parse_record(&sample_record()).unwrap();
        assert_eq!(record.track_name, "Bohemian Rhapsody");
        assert_eq!(record.artist_name, "Queen");
        assert_eq!(record.album_name, "A Night at the Opera");
        assert!(!record.instrumental);
        assert!(record.plain_lyrics.contains("real life"));
    }

    #[test]
    fn parse_record_falls_back_to_synced_lyrics() {
        let value = json!({
            "trackName": "T",
            "artistName": "A",
            "syncedLyrics": "[00:00.00] hello\n[00:05.00] world"
        });
        let record = parse_record(&value).unwrap();
        assert_eq!(record.plain_lyrics, "hello\nworld");
    }

    #[test]
    fn parse_record_accepts_instrumental_with_empty_lyrics() {
        let value = json!({
            "trackName": "Interlude",
            "artistName": "A",
            "instrumental": true,
            "plainLyrics": ""
        });
        let record = parse_record(&value).unwrap();
        assert!(record.instrumental);
        assert!(record.plain_lyrics.is_empty());
    }

    #[test]
    fn parse_record_rejects_responses_without_text() {
        let value = json!({
            "trackName": "T",
            "artistName": "A"
        });
        assert!(parse_record(&value).is_none());
    }

    #[test]
    fn strip_sync_timestamps_preserves_language_and_labels() {
        let input = "[00:00.15] ボヘミアン\n[Chorus] la la\n[01:02.30] end";
        assert_eq!(
            strip_sync_timestamps(input),
            "ボヘミアン\n[Chorus] la la\nend"
        );
    }

    #[test]
    fn chunk_lyrics_fits_within_limit_and_respects_lines() {
        let text = "aaa\nbbb\nccc\nddd";
        let chunks = chunk_lyrics(text, 7);
        for chunk in &chunks {
            assert!(chunk.len() <= 7);
        }
        assert_eq!(chunks.join("\n"), text);
    }

    #[test]
    fn chunk_lyrics_splits_long_lines_safely() {
        let long = "a".repeat(50);
        let chunks = chunk_lyrics(&long, 20);
        assert!(chunks.len() >= 3);
        for chunk in &chunks {
            assert!(chunk.len() <= 20);
        }
        assert_eq!(chunks.join(""), long);
    }

    #[test]
    fn chunk_lyrics_handles_unicode_boundaries() {
        // Each Japanese hiragana is 3 UTF-8 bytes; limit of 7 bytes must
        // never slice a character in half.
        let text = "あいうえおかきくけこ";
        let chunks = chunk_lyrics(text, 7);
        for chunk in &chunks {
            assert!(chunk.len() <= 7);
            assert!(chunk.chars().count() <= 2);
        }
        assert_eq!(chunks.join(""), text);
    }

    #[test]
    fn chunk_lyrics_returns_empty_for_empty_input() {
        assert!(chunk_lyrics("", 100).is_empty());
    }

    #[test]
    fn parse_query_splits_artist_and_title() {
        assert_eq!(
            parse_query("Queen - Bohemian Rhapsody"),
            ("Bohemian Rhapsody".to_owned(), "Queen".to_owned())
        );
        assert_eq!(
            parse_query("  Artist  -  Title  "),
            ("Title".to_owned(), "Artist".to_owned())
        );
    }

    #[test]
    fn parse_query_falls_back_to_plain_track() {
        assert_eq!(
            parse_query("Bohemian Rhapsody"),
            ("Bohemian Rhapsody".to_owned(), String::new())
        );
        assert_eq!(
            parse_query(" - orphan"),
            ("- orphan".to_owned(), String::new())
        );
    }

    #[test]
    fn embed_limit_leaves_headroom_for_discord_cap() {
        const { assert!(EMBED_DESCRIPTION_LIMIT <= 4096) };
        const { assert!(EMBED_DESCRIPTION_LIMIT >= 3000) };
    }
}
