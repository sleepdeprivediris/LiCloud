/// SoundCloud API client wrapper for LiCloud.

use rsoundcloud::{CollectionParams, SearchApi, SoundCloudClient};

/// Percent-encode a string for use in a query parameter value.
fn encode_query(s: &str) -> String {
    s.replace(' ', "%20")
        .replace('&', "%26")
        .replace('+', "%2B")
        .replace('=', "%3D")
}

/// Search SoundCloud for tracks matching `query` and return a list of track titles.
pub async fn search_tracks(query: &str) -> Result<Vec<String>, Box<dyn std::error::Error + Send + Sync>> {
    let client = SoundCloudClient::default().await?;
    let params = CollectionParams::default();
    let tracks = client.search_tracks(query.to_string(), params).await?;
    Ok(tracks.into_iter().map(|t| t.track.title.clone()).collect())
}

/// Given a track id, return a playable stream URL by resolving the first suitable
/// transcoding from the track's `media.transcodings` list.
pub async fn get_stream_url(track_id: u64) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let client = SoundCloudClient::default().await?;

    // Fetch the full track to read media.transcodings and track_authorization
    let track: rsoundcloud::models::track::Track = serde_json::from_str(
        &client.api_get(&format!("/tracks/{track_id}"), rsoundcloud::http::Query::new()).await?
    )?;

    let transcodings = &track.track.media.transcodings;
    if transcodings.is_empty() {
        return Err("Track has no transcoding entries".into());
    }

    // Prefer progressive (hls=false) over HLS, and pick the first one.
    let preferred = transcodings
        .iter()
        .find(|t| !t.format.mime_type.contains("dash") && !t.format.mime_type.contains("hls"))
        .or_else(|| transcodings.first())
        .ok_or("No transcoding entries available")?;

    let transcoding_url = &preferred.url;

    // Request the transcoding manifest directly with reqwest (the URL is already absolute).
    let client_id = SoundCloudClient::generate_client_id().await?;
    let query_string = format!(
        "client_id={}&track_authorization={}",
        encode_query(&client_id),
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

    #[tokio::test]
    async fn search_lofi() {
        let titles = search_tracks("lofi").await.unwrap();
        for title in &titles {
            println!("{title}");
        }
        assert!(!titles.is_empty());
    }

    #[tokio::test]
    async fn get_stream_url_first_5_lofi() {
        let client = SoundCloudClient::default().await.unwrap();
        let params = CollectionParams::default();
        let tracks = client.search_tracks("lofi".to_string(), params).await.unwrap();
        for track in tracks.iter().take(5) {
            let title = &track.track.title;
            let id = track.track.id;
            match get_stream_url(id).await {
                Ok(url) => println!("{title}: {url}"),
                Err(e) => println!("{title}: ERROR — {e}"),
            }
        }
    }
}
