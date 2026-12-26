//! SoundCloud tracks inside core: ids look like "SOUNDCLOUD:<track number>".

pub const SC_PREFIX: &str = "SOUNDCLOUD:";

pub fn is_soundcloud(video_id: &str) -> bool {
    video_id.starts_with(SC_PREFIX)
}

pub fn track_id(video_id: &str) -> Option<u64> {
    video_id.strip_prefix(SC_PREFIX)?.parse().ok()
}
