/// SoundCloud API client wrapper for LiCloud.

use rsoundcloud::{CollectionParams, SearchApi, SoundCloudClient};

/// Search SoundCloud for tracks matching `query` and return a list of track titles.
pub async fn search_tracks(query: &str) -> Result<Vec<String>, Box<dyn std::error::Error + Send + Sync>> {
    let client = SoundCloudClient::default().await?;
    let params = CollectionParams::default();
    let tracks = client.search_tracks(query.to_string(), params).await?;
    Ok(tracks.into_iter().map(|t| t.track.title.clone()).collect())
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
}
