/// SoundCloud API client wrapper for LiCloud.

use rsoundcloud::{CollectionParams, SearchApi, SoundCloudClient};
use rsoundcloud::models::track::Transcoding;
use tokio::sync::OnceCell;

static CLIENT_ID: OnceCell<String> = OnceCell::const_new();

/// Fetch and cache the SoundCloud client ID once per program run.
async fn client_id() -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    CLIENT_ID
        .get_or_try_init(|| async {
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(
                SoundCloudClient::generate_client_id().await?,
            )
        })
        .await
        .map(|s| s.clone())
}

/// Rank a transcoding by how likely it is to return a usable stream URL when fetched.
/// Returns `Some(rank)` for known-safe progressive formats (higher = better quality),
/// or `None` for exotic/encrypted protocols that we should skip.
fn safe_format_rank(t: &Transcoding) -> Option<u32> {
    let mime = t.format.mime_type.to_lowercase();
    let protocol = t.format.protocol.to_lowercase();

    // Skip anything that isn't a basic progressive or simple HLS AAC stream.
    // Known-safe formats:
    //   - audio/mp4 with codecs="mp4a.*" (AAC in MP4) — returns a direct .m3u8 → audio URL
    //   - audio/aac (raw AAC)
    // Skip: DASH, CTR-encrypted HLS, CBC-encrypted HLS, opus/MP3 variants that need special handling
    if protocol.contains("dash") {
        return None;
    }
    if mime.contains("ctr-encrypted") || mime.contains("cbc-encrypted") {
        return None;
    }
    // Accept AAC in MP4 (the most common safe format).
    // Use the preset name (e.g. "aac_160k", "aac_96k") for ranking since the quality
    // field is unreliable — it uses labels like "sq"/"lq" that don't distinguish bitrate.
    if mime.contains("mp4") && mime.contains("mp4a") {
        return Some(match t.preset.to_lowercase().as_str() {
            p if p.contains("160k") => 3,
            p if p.contains("128k") => 2,
            p if p.contains("96k") => 1,
            _ => 0,
        });
    }
    if mime.contains("aac") {
        return Some(0);
    }

    // Unknown format — don't risk it
    None
}

/// Percent-encode a string for use in a query parameter value.
fn encode_query(s: &str) -> String {
    s.replace(' ', "%20")
        .replace('&', "%26")
        .replace('+', "%2B")
        .replace('=', "%3D")
}

/// A SoundCloud track returned by search.
#[derive(Debug, Clone)]
pub struct ScTrack {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
    pub artwork_url: Option<String>,
}

/// Search SoundCloud for tracks matching `query` and return a list of track info.
pub async fn search_tracks(query: &str) -> Result<Vec<ScTrack>, Box<dyn std::error::Error + Send + Sync>> {
    let id = client_id().await?;
    let client = SoundCloudClient::new(Some(id), None).await?;
    let params = CollectionParams::default();
    let tracks = client.search_tracks(query.to_string(), params).await?;
    Ok(tracks.into_iter().map(|t| ScTrack {
        id: t.track.id,
        title: t.track.title,
        artist: t.user.username,
        duration_ms: t.track.duration as u64,
        artwork_url: t.track.artwork_url,
    }).collect())
}

/// Given a track id, return a playable stream URL by resolving the first suitable
/// transcoding from the track's `media.transcodings` list.
pub async fn get_stream_url(track_id: u64) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let id = client_id().await?;
    let client = SoundCloudClient::new(Some(id.clone()), None).await?;

    // Fetch the full track to read media.transcodings and track_authorization
    let track: rsoundcloud::models::track::Track = serde_json::from_str(
        &client.api_get(&format!("/tracks/{track_id}"), rsoundcloud::http::Query::new()).await?
    )?;

    let transcodings = &track.track.media.transcodings;
    if transcodings.is_empty() {
        return Err("Track has no transcoding entries".into());
    }

    // Pick the highest-quality transcoding that we know returns a usable stream URL.
    let preferred = transcodings
        .iter()
        .filter_map(|t| safe_format_rank(t).map(|rank| (t, rank)))
        .max_by_key(|&(_, rank)| rank)
        .map(|(t, _)| t)
        .ok_or("No supported transcoding formats available")?;

    let transcoding_url = &preferred.url;

    // Request the transcoding manifest directly with reqwest (the URL is already absolute).
    let query_string = format!(
        "client_id={}&track_authorization={}",
        encode_query(&id),
        encode_query(&track.track.track_authorization)
    );

    let url = if query_string.is_empty() {
        transcoding_url.clone()
    } else {
        format!("{transcoding_url}?{query_string}")
    };

    let body = reqwest::get(&url).await?.text().await?;
    let manifest: serde_json::Value = serde_json::from_str(&body)?;

    // The manifest JSON has a top-level "url" field pointing to the actual stream.
    manifest["url"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| "Transcoding manifest has no url field".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsoundcloud::MeApi;

    #[tokio::test]
    #[ignore] // needs SOUNDCLOUD_TOKEN in the environment (never in code!)
    async fn me_with_token() {
        let token = std::env::var("SOUNDCLOUD_TOKEN").expect("set SOUNDCLOUD_TOKEN first");
        let id = client_id().await.unwrap().to_string();
        let client = SoundCloudClient::new(Some(id), Some(token)).await.unwrap();
        let me = client.get_me().await.unwrap();
            println!("logged in as: {}", me.user.username);
    }

    #[tokio::test]
    async fn search_lofi() {
        let tracks = search_tracks("lofi").await.unwrap();
        for t in &tracks {
            println!("{} | {} | {}", t.id, t.artist, t.title);
        }
        assert!(!tracks.is_empty());
    }

    #[tokio::test]
    async fn get_stream_url_first_5_lofi() {
        let client = SoundCloudClient::default().await.unwrap();
        let params = CollectionParams::default();
        let tracks = client.search_tracks("lofi".to_string(), params).await.unwrap();
        let mut resolved = 0usize;
        for track in tracks.iter().take(5) {
            let title = &track.track.title;
            let id = track.track.id;
            match get_stream_url(id).await {
                Ok(url) => { println!("{title}: {url}"); resolved += 1; }
                Err(e) => println!("{title}: ERROR — {e}"),
            }
        }
        assert!(resolved > 0, "None of the first 5 lofi tracks returned a stream URL (resolved: {resolved})");
    }
}
