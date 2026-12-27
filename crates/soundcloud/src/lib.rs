use rsoundcloud::models::track::Track;
use rsoundcloud::models::track::Transcoding;
/// SoundCloud API client wrapper for LiCloud.
use rsoundcloud::{CollectionParams, MeApi, SearchApi, SoundCloudClient};
use serde::Deserialize;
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
    s.replace(' ', "%20").replace('&', "%26").replace('+', "%2B").replace('=', "%3D")
}

/// SoundCloud track returned by search.
#[derive(Debug, Clone)]
pub struct ScTrack {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
    pub artwork_url: Option<String>,
}

/// Lightweight deserialization of a track object from the API v2 likes endpoint.
#[derive(Deserialize)]
struct V2Track {
    id: u64,
    title: String,
    #[serde(deserialize_with = "deserialize_duration")]
    duration: i64,
    artwork_url: Option<String>,
    user: V2User,
}

#[derive(Deserialize)]
struct V2User {
    username: String,
}

/// Deserialize duration from either a number or a null (some tracks omit it).
fn deserialize_duration<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = serde_json::Value::deserialize(deserializer)?;
    Ok(val.as_i64().unwrap_or(0))
}

/// One entry in the `collection` array of the likes endpoint.
#[derive(Deserialize)]
struct LikeEntry {
    track: V2Track,
}

/// Top-level response from `/users/{id}/track_likes`.
#[derive(Deserialize)]
struct LikesResponse {
    collection: Vec<LikeEntry>,
    next_href: Option<String>,
}

/// A full SoundCloud track as LiCloud's own `ScTrack` (the uploader is the "artist").
fn to_sc(t: Track) -> ScTrack {
    ScTrack {
        id: t.track.id,
        title: t.track.title,
        artist: t.user.username,
        duration_ms: t.track.duration as u64,
        artwork_url: t.track.artwork_url,
    }
}

/// Search SoundCloud for tracks matching `query` and return a list of track info.
pub async fn search_tracks(
    query: &str,
) -> Result<Vec<ScTrack>, Box<dyn std::error::Error + Send + Sync>> {
    let id = client_id().await?;
    let client = SoundCloudClient::new(Some(id), None).await?;
    let params = CollectionParams::default();
    let tracks = client.search_tracks(query.to_string(), params).await?;
    Ok(tracks.into_iter().map(to_sc).collect())
}

/// The signed-in user's liked tracks. Needs their OAuth token.
/// Uses the API v2 likes endpoint directly (no get_user_likes / get_tracks).
pub async fn liked_tracks(
    token: &str,
) -> Result<Vec<ScTrack>, Box<dyn std::error::Error + Send + Sync>> {
    let client_id = client_id().await?;

    // 1. Resolve user_id via authenticated GET https://api.soundcloud.com/me
    let client = SoundCloudClient::new(Some(client_id.clone()), Some(token.to_string())).await?;
    let me = client.get_me().await?;
    let user_id = me.user.id;

    // 2. Paginate through /users/{user_id}/track_likes (API v2)
    let base_url = format!(
        "https://api-v2.soundcloud.com/users/{}/track_likes?limit=200&linked_partitioning=1",
        user_id
    );

    let mut result: Vec<ScTrack> = Vec::new();
    let mut next_href: Option<String> = Some(base_url);
    let mut pages = 0u32;
    const MAX_PAGES: u32 = 10;

    while let Some(url) = next_href.take() {
        pages += 1;
        if pages > MAX_PAGES {
            eprintln!("liked_tracks: stopped after {} pages", MAX_PAGES);
            break;
        }

        // Build full URL — next_href may already include client_id, but ensure it's present
        let url = if url.contains("client_id=") {
            url
        } else {
            format!("{}&client_id={}", url, client_id)
        };

        let resp = reqwest::Client::new()
            .get(&url)
            .header("Authorization", format!("OAuth {}", token))
            .send()
            .await?;
        let body = resp.text().await?;

        let likes: LikesResponse = serde_json::from_str(&body)
            .map_err(|e| format!("failed to parse likes page {}: {}", pages, e))?;

        for entry in likes.collection {
            let t = &entry.track;
            result.push(ScTrack {
                id: t.id,
                title: t.title.clone(),
                artist: t.user.username.clone(),
                duration_ms: (t.duration.max(0) as u64) * 1_000,
                artwork_url: t.artwork_url.clone(),
            });
        }

        next_href = likes.next_href;
    }

    Ok(result)
}

/// Given a track id, return a playable stream URL by resolving the first suitable
/// transcoding from the track's `media.transcodings` list.
/// When `token` is provided, the client authenticates with OAuth (needed for some tracks).
pub async fn get_stream_url(
    track_id: u64,
    token: Option<String>,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let id = client_id().await?;
    let client = SoundCloudClient::new(Some(id.clone()), token).await?;

    // Fetch the full track to read media.transcodings and track_authorization
    let track: rsoundcloud::models::track::Track = serde_json::from_str(
        &client.api_get(&format!("/tracks/{track_id}"), rsoundcloud::http::Query::new()).await?,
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

/// Like (love) a track on SoundCloud. Needs the user's OAuth token.
pub async fn like_track(
    track_id: u64,
    token: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let client = reqwest::Client::new();
    client
        .put(format!("https://api.soundcloud.com/tracks/{}/love", track_id))
        .header("Authorization", format!("OAuth {}", token))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

/// Remove a like from a track on SoundCloud.
pub async fn unlike_track(
    track_id: u64,
    token: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let client = reqwest::Client::new();
    client
        .delete(format!("https://api.soundcloud.com/tracks/{}/love", track_id))
        .header("Authorization", format!("OAuth {}", token))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsoundcloud::MeApi;

    #[tokio::test]
    #[ignore] // needs SOUNDCLOUD_TOKEN in the environment
    async fn my_likes() {
        let token = std::env::var("SOUNDCLOUD_TOKEN").expect("set SOUNDCLOUD_TOKEN first");
        let likes = liked_tracks(&token).await.unwrap();
        println!("{} liked tracks", likes.len());
        for t in likes.iter().take(5) {
            println!("{} | {} | {}", t.id, t.artist, t.title);
        }
        assert!(!likes.is_empty());
    }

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
            match get_stream_url(id, None).await {
                Ok(url) => {
                    println!("{title}: {url}");
                    resolved += 1;
                }
                Err(e) => println!("{title}: ERROR — {e}"),
            }
        }
        assert!(
            resolved > 0,
            "None of the first 5 lofi tracks returned a stream URL (resolved: {resolved})"
        );
    }
}
