use rsoundcloud::models::track::Track;
use rsoundcloud::models::track::Transcoding;
/// SoundCloud API client wrapper for LiCloud.
use rsoundcloud::{CollectionParams, MeApi, MiscApi, SearchApi, SoundCloudClient};
use serde::Deserialize;

use tokio::sync::Mutex;

type SCResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

static CLIENT_ID: Mutex<Option<String>> = Mutex::const_new(None);

/// Fetch and cache the SoundCloud client ID once per program run.
async fn client_id() -> SCResult<String> {
    let mut guard = CLIENT_ID.lock().await;

    // Return cached value if present.
    if let Some(id) = &*guard {
        return Ok(id.clone());
    }

    // Fetch a new client ID from SoundCloud's frontend assets.
    let id = SoundCloudClient::generate_client_id().await?;
    *guard = Some(id.clone());
    Ok(id)
}

/// Invalidate the cached client ID so the next call re-fetches it.
/// Call this when an API response suggests the client ID is stale
/// (e.g. 403 / 401 errors).
pub async fn invalidate_client_id() {
    let mut guard = CLIENT_ID.lock().await;
    *guard = None;
}

/// Rank a transcoding by how likely it is to return a usable stream URL when fetched.
/// Returns `Some(rank)` for known-safe progressive formats (higher = better quality),
/// or `None` for exotic/encrypted protocols that we should skip.
fn safe_format_rank(t: &Transcoding) -> Option<u32> {
    let mime = t.format.mime_type.to_lowercase();
    let protocol = t.format.protocol.to_lowercase();

    // Skip anything that isn't a basic progressive or simple HLS AAC stream.
    // Known-safe formats:
    //   - audio/mp4 with codecs="mp4a.*" (AAC in MP4) returns a direct .m3u8 → audio URL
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
    // field is unreliable, it uses labels like "sq"/"lq" that don't distinguish bitrate.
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

    // Unknown format, don't risk it
    None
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
pub async fn search_tracks(query: &str) -> SCResult<Vec<ScTrack>> {
    let id = client_id().await?;
    let client = SoundCloudClient::new(Some(id), None).await?;
    let params = CollectionParams::new(Some(50), Some(0));

    match client.search_tracks(query.to_string(), params).await {
        Ok(tracks) => Ok(tracks.into_iter().map(to_sc).collect()),
        Err(_e) => {
            // Client ID may be stale — clear and retry once.
            invalidate_client_id().await;
            let id = client_id().await?;
            let client = SoundCloudClient::new(Some(id), None).await?;
            let params = CollectionParams::new(Some(50), Some(0));
            let tracks = client.search_tracks(query.to_string(), params).await?;
            Ok(tracks.into_iter().map(to_sc).collect())
        }
    }
}

/// The signed-in user's liked tracks. Needs their OAuth token.
/// Uses the API v2 likes endpoint directly (no get_user_likes / get_tracks).
pub async fn liked_tracks(token: &str) -> SCResult<Vec<ScTrack>> {
    let result = do_liked(token).await;
    match result {
        Ok(v) => Ok(v),
        Err(first_err) => {
            invalidate_client_id().await;
            do_liked(token).await.map_err(|second_err| {
                format!("request failed twice (first: {}, second: {})", first_err, second_err)
                    .into()
            })
        }
    }
}

async fn do_liked(token: &str) -> SCResult<Vec<ScTrack>> {
    let id = client_id().await?;

    // 1. Resolve user_id via authenticated GET https://api.soundcloud.com/me
    let client = SoundCloudClient::new(Some(id.clone()), Some(token.to_string())).await?;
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
        let url =
            if url.contains("client_id=") { url } else { format!("{}&client_id={}", url, id) };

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
pub async fn get_stream_url(track_id: u64, token: Option<String>) -> SCResult<String> {
    let result = do_stream(track_id, token.clone()).await;
    match result {
        Ok(v) => Ok(v),
        Err(first_err) => {
            invalidate_client_id().await;
            do_stream(track_id, token).await.map_err(|second_err| {
                format!("request failed twice (first: {}, second: {})", first_err, second_err)
                    .into()
            })
        }
    }
}

async fn do_stream(track_id: u64, token: Option<String>) -> SCResult<String> {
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

    let url = &preferred.url;

    // Request the transcoding manifest directly with reqwest (the URL is already absolute).
    let body = reqwest::Client::new()
        .get(url)
        .query(&[("client_id", &id), ("track_authorization", &track.track.track_authorization)])
        .send()
        .await?
        .text()
        .await?;
    let manifest: serde_json::Value = serde_json::from_str(&body)?;

    // The manifest JSON has a top-level "url" field pointing to the actual stream.
    manifest["url"].as_str().map(String::from).ok_or("Transcoding manifest has no url field".into())
}

/// Like (love) a track on SoundCloud. Needs the user's OAuth token.
pub async fn like_track(track_id: u64, token: &str) -> SCResult<()> {
    let id = client_id().await?;
    let client = SoundCloudClient::new(Some(id.clone()), Some(token.to_string())).await?;
    let me = client.get_me().await?;

    let r = reqwest::Client::new()
    .put(format!(
        "https://api-v2.soundcloud.com/users/{}/track_likes/{}",
        me.user.id, track_id
    ))
    .query(&[("client_id", &id)])
    .header("Authorization", format!("OAuth {}", token))
    .header("User-Agent", rsoundcloud_user_agent())
    .body("")
    .send()
    .await?;

    if r.status().is_success() {
        Ok(())
    } else {
        Err(format!("like failed: {}", r.status()).into())
    }
}

fn rsoundcloud_user_agent() -> &'static str {
    rsoundcloud::DEFAULT_USER_AGENT
}

/// Remove a like from a track on SoundCloud.
pub async fn unlike_track(track_id: u64, token: &str) -> SCResult<()> {
    let id = client_id().await?;

    // Try the official public API first (with proper headers).
    let resp = reqwest::Client::new()
        .delete(format!("https://api.soundcloud.com/likes/tracks/{}", track_id))
        .query(&[("client_id", &id)])
        .header("Authorization", format!("OAuth {}", token))
        .header("Accept", "application/json; charset=utf-8")
        .header(
            "User-Agent",
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .send()
        .await;

    match resp {
        Ok(r) if r.status().is_success() => Ok(()),
        Ok(r) => {
            let status = r.status();
            let body = r.text().await.unwrap_or_default();
            Err(format!("unlike failed: {} {}", status, body).into())
        }
        Err(e) => Err(format!("unlike request failed: {}", e).into()),
    }
}

/// Resolve a SoundCloud URL to a track ID via the `/resolve` endpoint.
pub async fn resolve_url(url: &str) -> SCResult<ScTrack> {
    let id = client_id().await?;
    let client = SoundCloudClient::new(Some(id), None).await?;
    Ok(to_sc(client.resolve_track(url).await?))
}

/// The SoundCloud username a token belongs to. A stale or wrong token gives an error (401).
pub async fn username(token: &str) -> SCResult<String> {
    let id = client_id().await?;
    let client = SoundCloudClient::new(Some(id), Some(token.to_string())).await?;
    Ok(client.get_me().await?.user.username)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsoundcloud::MeApi;

    #[tokio::test]
    #[ignore] // needs SOUNDCLOUD_TOKEN in the environment
    async fn stream_with_and_without_token() {
        let track = 2433020955; // atelier dessin
        let token = std::env::var("SOUNDCLOUD_TOKEN").expect("set SOUNDCLOUD_TOKEN first");
        println!("without token: {:?}", get_stream_url(track, None).await.map(|u| u.len()));
        println!("with token:    {:?}", get_stream_url(track, Some(token)).await.map(|u| u.len()));
    }

    #[tokio::test]
    async fn resolves_a_track_url() {
        let got = resolve_url("https://soundcloud.com/973badvibezgirl/beauty-sleep_inst").await;
        println!("{:?}", got.as_ref().map(|t| (&t.artist, &t.title)));
        assert!(got.is_ok());
    }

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
