//! SoundCloud tracks inside core: ids look like "SOUNDCLOUD:<track number>".

use reqwest::Url;
use std::collections::HashMap;

use crate::orchestrator::PlaybackData;
use innertube::SongItem;

pub const SC_PREFIX: &str = "SOUNDCLOUD:";

pub fn is_soundcloud(video_id: &str) -> bool {
    video_id.starts_with(SC_PREFIX)
}

pub fn track_id(video_id: &str) -> Option<u64> {
    video_id.strip_prefix(SC_PREFIX)?.parse().ok()
}

/// Whether `input` looks like a SoundCloud track URL.
/// Returns the trimmed URL string if so, `None` otherwise.
/// This is synchronous — it does not make any network requests.
pub fn is_soundcloud_url(input: &str) -> Option<String> {
    let text = input.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }

    // Handle bare `soundcloud:123456` scheme format.
    if let Some(rest) = text.strip_prefix("soundcloud:") {
        let rest = rest.trim();
        if rest.parse::<u64>().is_ok() {
            return Some(text.to_owned());
        }
        // Could be a slug like `soundcloud:artist/track` — treat as URL.
        if !rest.is_empty() && !rest.contains(char::is_whitespace) {
            return Some(text.to_owned());
        }
    }

    let has_scheme = text.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("http://"))
        || text.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://"));
    let url_input = if has_scheme { text.to_owned() } else { format!("https://{text}") };
    let u = Url::parse(&url_input).ok()?;
    let host = u.host_str()?;

    // Accept soundcloud.com and on.soundcloud.com (short links).
    if host != "soundcloud.com" && host != "on.soundcloud.com" {
        return None;
    }

    // Skip non-track paths.
    let path = u.path().trim_start_matches('/');
    if path.is_empty() || path == "/" {
        return None;
    }
    let segs: Vec<&str> = path.split('/').collect();

    // on.soundcloud.com short links: single segment after host.
    if host == "on.soundcloud.com" && segs.len() == 1 && !segs[0].is_empty() {
        return Some(text.to_owned());
    }

    // soundcloud.com/artist/track or /sets/playlist etc.
    // Require at least two path segments for full domain.
    if host == "soundcloud.com" && segs.len() < 2 {
        return None;
    }

    Some(text.to_owned())
}

/// Resolve a SoundCloud URL to a track ID via the API.
/// A pasted SoundCloud link as a ready-to-play song (title, artist, cover, length).
pub async fn resolve_url(url: &str) -> Result<SongItem, String> {
    soundcloud::resolve_url(url)
    .await
    .map(|t| to_song(&t))
    .map_err(|e| e.to_string())
}

/// Who a SoundCloud token logs in as; checks the token when it's saved.
pub async fn username(token: &str) -> Result<String, String> {
    soundcloud::username(token).await.map_err(|e| e.to_string())
}

/// Build what the player needs to play a SoundCloud track.
pub async fn playback_data(video_id: &str, token: Option<String>) -> Result<PlaybackData, String> {
    let id = track_id(video_id).ok_or("not a SoundCloud id")?;
    let stream_url = soundcloud::get_stream_url(id, token).await.map_err(|e| e.to_string())?;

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

/// Turn a SoundCloud search result into the item every list, queue and player in the app uses.
pub fn to_song(t: &soundcloud::ScTrack) -> SongItem {
    let secs = t.duration_ms / 1000;
    SongItem {
        video_id: format!("{SC_PREFIX}{}", t.id),
        title: t.title.clone(),
        artists: t.artist.clone(),
        album: None,
        album_id: None,
        duration: (secs > 0).then(|| format!("{}:{:02}", secs / 60, secs % 60)),
        // SoundCloud's "-large" artwork is only 100x100; ask for the 500x500 version.
        thumbnail: t.artwork_url.as_ref().map(|u| u.replace("-large", "-t500x500")),
        ..Default::default()
    }
}

/// Search SoundCloud and return ready-to-display songs.
pub async fn search(query: &str) -> Result<Vec<SongItem>, String> {
    let tracks = soundcloud::search_tracks(query).await.map_err(|e| e.to_string())?;
    Ok(tracks.iter().map(to_song).collect())
}

/// The signed-in user's liked tracks from SoundCloud, as ready-to-display songs.
pub async fn liked_songs(token: &str) -> Result<Vec<SongItem>, String> {
    let tracks = soundcloud::liked_tracks(token).await.map_err(|e| e.to_string())?;
    Ok(tracks.iter().map(to_song).collect())
}

/// Like a SoundCloud track (optimistic UI handles the rest).
pub async fn like(track_id: u64, token: &str) -> Result<(), String> {
    soundcloud::like_track(track_id, token).await.map_err(|e| e.to_string())
}

/// Unlike a SoundCloud track.
pub async fn unlike(track_id: u64, token: &str) -> Result<(), String> {
    soundcloud::unlike_track(track_id, token).await.map_err(|e| e.to_string())
}

/// A title reduced to what both platforms agree on: lowercase, without
/// bracketed extras like "(Official Video)" or "[FREE DL]".
pub fn clean_title(title: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in title.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "4:28" -> 268 seconds. Also handles "1:02:03". None if it isn't a duration.
pub fn duration_secs(d: &str) -> Option<u64> {
    d.split(':').try_fold(0u64, |total, part| Some(total * 60 + part.trim().parse::<u64>().ok()?))
}

/// Whether a YouTube song and a SoundCloud song are the same recording.
pub fn same_song(yt: &SongItem, sc: &SongItem) -> bool {
    let (a, b) = (clean_title(&yt.title), clean_title(&sc.title));
    if a.is_empty() {
        return false;
    }
    let title_ok = b == a || b.ends_with(&format!(" - {a}"));
    let secs = |s: &SongItem| s.duration.as_deref().and_then(duration_secs);
    let length_ok = match (secs(yt), secs(sc)) {
        (Some(x), Some(y)) => x.abs_diff(y) <= 3,
        _ => false,
    };
    title_ok && length_ok
}

/// One list from both platforms: each song once (from the preferred platform when it is on both),
/// in YouTube's order, with the songs only SoundCloud has woven in one after every two others —
/// so an endless list that keeps loading YouTube pages never pushes them out of sight.
pub fn merge(yt: &[SongItem], sc: &[SongItem], prefer_sc: bool) -> Vec<SongItem> {
    let mut used = vec![false; sc.len()];
    let mut main = Vec::with_capacity(yt.len());
    for y in yt {
        let twin = sc.iter().enumerate().find(|(i, s)| !used[*i] && same_song(y, s));
        match twin {
            Some((i, s)) => {
                used[i] = true;
                main.push(if prefer_sc {
                    // SoundCloud has no explicit flag or album; its YouTube twin knows both.
                    SongItem { explicit: y.explicit, album: y.album.clone(), ..s.clone() }
                } else {
                    y.clone()
                });
            }
            None => main.push(y.clone()),
        }
    }
    let mut extra = sc.iter().zip(&used).filter(|(_, u)| !**u).map(|(s, _)| s.clone());
    let mut out = Vec::with_capacity(main.len() + sc.len());
    for (i, s) in main.into_iter().enumerate() {
        out.push(s);
        if i % 2 == 1 {
            out.extend(extra.next());
        }
    }
    out.extend(extra);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_without_duplicates() {
        let s = |id: &str, title: &str, d: &str| SongItem {
            video_id: id.into(),
            title: title.into(),
            duration: Some(d.into()),
            ..Default::default()
        };
        let yt = vec![s("ytA", "Song A", "3:00"), s("ytB", "Song B", "4:00")];
        let sc = vec![
            s("SOUNDCLOUD:1", "Artist - Song A", "3:01"),
            s("SOUNDCLOUD:2", "Only On SC", "2:00"),
        ];

        let ids = |v: Vec<SongItem>| v.into_iter().map(|x| x.video_id).collect::<Vec<_>>();
        assert_eq!(ids(merge(&yt, &sc, false)), ["ytA", "ytB", "SOUNDCLOUD:2"]);
        assert_eq!(ids(merge(&yt, &sc, true)), ["SOUNDCLOUD:1", "ytB", "SOUNDCLOUD:2"]);
    }

    #[test]
    fn matches_same_song() {
        let yt = SongItem {
            title: "WANNACRY".into(),
            duration: Some("4:28".into()),
            ..Default::default()
        };
        let sc = SongItem {
            title: "NINAJIRACHI, PORTER ROBINSON - WANNACRY [FREE DL]".into(),
            duration: Some("4:29".into()),
            ..Default::default()
        };
        let remix = SongItem {
            title: "WANNACRY (Remix)".into(),
            duration: Some("3:10".into()),
            ..Default::default()
        };
        assert!(same_song(&yt, &sc));
        assert!(!same_song(&yt, &remix));
    }

    #[test]
    fn parses_durations() {
        assert_eq!(duration_secs("4:28"), Some(268));
        assert_eq!(duration_secs("1:02:03"), Some(3723));
        assert_eq!(duration_secs("nope"), None);
    }

    #[test]
    fn cleans_titles() {
        assert_eq!(clean_title("WANNACRY (Xaev Remix) [FREE DL]"), "wannacry");
        assert_eq!(clean_title("Bureau  Vianney [ft. K-Pri$un]"), "bureau vianney");
    }

    #[test]
    fn recognizes_ids() {
        assert!(is_soundcloud("SOUNDCLOUD:2444399448"));
        assert!(!is_soundcloud("dQw4w9WgXcQ"));
        assert_eq!(track_id("SOUNDCLOUD:2444399448"), Some(2444399448));
        assert_eq!(track_id("SOUNDCLOUD:notanumber"), None);
    }

    #[tokio::test]
    async fn resolves_a_real_track() {
        let data = playback_data("SOUNDCLOUD:2444399448", None).await.unwrap();
        println!("{}", data.stream_url);
        assert!(data.stream_url.starts_with("https://"));
        assert_eq!(data.stream_client, "soundcloud");
    }

    #[tokio::test]
    async fn search_gives_playable_songs() {
        let songs = search("lofi").await.unwrap();
        assert!(!songs.is_empty());
        for s in songs.iter().take(3) {
            println!(
                "{} | {} | {} | {:?} | {:?}",
                s.video_id, s.artists, s.title, s.duration, s.thumbnail
            );
            assert!(is_soundcloud(&s.video_id));
        }
    }
}
