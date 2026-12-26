//! SoundCloud tracks inside core: ids look like "SOUNDCLOUD:<track number>".

pub const SC_PREFIX: &str = "SOUNDCLOUD:";

pub fn is_soundcloud(video_id: &str) -> bool {
    video_id.starts_with(SC_PREFIX)
}

pub fn track_id(video_id: &str) -> Option<u64> {
    video_id.strip_prefix(SC_PREFIX)?.parse().ok()
}

use crate::orchestrator::PlaybackData;
use std::collections::HashMap;

/// Build what the player needs to play a SoundCloud track.
pub async fn playback_data(video_id: &str) -> Result<PlaybackData, String> {
    let id = track_id(video_id).ok_or("not a SoundCloud id")?;
    let stream_url = soundcloud::get_stream_url(id)
    .await
    .map_err(|e| e.to_string())?;

    Ok(PlaybackData {
        video_id: video_id.to_owned(),
       stream_url,
       itag: 0,
       headers: HashMap::new(),
       // SoundCloud stream URLs expire; keep the cache well inside that.
       expires_in_seconds: 30 * 60,
       loudness_db: None,
       playback_ping: None,
       title: None,
       artists: None,
       duration: None,
       is_video: None,
       is_episode: None,
       live: false,
       thumbnail: None,
       stream_client: "soundcloud".to_owned(),
    })
}
