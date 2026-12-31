//! Smart related-song recommendation & diversity filter for WinBar V3 Radio Mix.
//!
//! Scores `RD<VIDEO_ID>` candidates returned by `yt_dlp` so pressing **Next** feels like a real
//! music radio station instead of replaying search hits, lyrics duplicates, slowed/reverb clones,
//! Shorts, or 10-hour livestreams.

use std::collections::{HashMap, HashSet};

use crate::media::TrackInfo;

const NOISE_WORDS: &[&str] = &[
    "official", "video", "audio", "lyric", "lyrics", "full", "song", "hd", "4k", "8k", "hq", "mv",
    "music", "version", "slowed", "reverb", "remix", "lofi", "cover", "feat", "ft", "prod", "with",
    "the", "and", "from",
];

/// Normalizes a track title into meaningful alphanumeric tokens for duplicate detection.
pub fn normalized_title_tokens(title: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect();
    for tok in cleaned.split_whitespace() {
        if tok.len() >= 2 && !NOISE_WORDS.contains(&tok) {
            out.insert(tok.to_owned());
        }
    }
    out
}

/// Computes Jaccard similarity (`0.0..=1.0`) between two normalized title token sets.
pub fn token_similarity(a: &HashSet<String>, b: &HashSet<String>) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f32;
    let union = a.union(b).count() as f32;
    if union <= 0.0 { 0.0 } else { inter / union }
}

/// Returns `true` if `candidate` looks like a duplicate/cover/lyrics copy of `existing`.
pub fn is_near_duplicate_title(cand_tokens: &HashSet<String>, other: &HashSet<String>) -> bool {
    if cand_tokens.is_empty() || other.is_empty() {
        return false;
    }
    let sim = token_similarity(cand_tokens, other);
    if sim >= 0.72 {
        return true;
    }
    // Also catch cases where the shorter core song title is fully contained inside a noisy title.
    let (small, big) = if cand_tokens.len() <= other.len() {
        (cand_tokens, other)
    } else {
        (other, cand_tokens)
    };
    small.len() >= 2 && small.is_subset(big) && (small.len() as f32 / big.len() as f32) >= 0.6
}

/// Filters and ranks related YouTube Radio Mix tracks for smooth, diverse autoplay.
///
/// Rules:
/// - Excludes `exclude_refs` (already played / currently queued / seed track).
/// - Drops near-duplicate titles (lyrics/8K/slowed versions of the seed or earlier picked tracks).
/// - Prefers typical music durations (`60 s ..= 720 s`), falling back only if few candidates exist.
/// - Caps consecutive/total clustering from the same channel (`max 2` per artist in top batch)
///   so recommendations feel varied.
pub fn rank_related_tracks(
    seed: &TrackInfo,
    candidates: Vec<TrackInfo>,
    exclude_refs: &HashSet<String>,
    limit: usize,
) -> Vec<TrackInfo> {
    if limit == 0 || candidates.is_empty() {
        return Vec::new();
    }
    let mut seen_refs = exclude_refs.clone();
    seen_refs.insert(seed.reference.clone());

    let mut seen_titles: Vec<HashSet<String>> = vec![normalized_title_tokens(&seed.title)];
    let mut artist_counts: HashMap<String, usize> = HashMap::new();
    let seed_artist = seed.artist.trim().to_ascii_lowercase();

    // Separate preferred-duration music tracks from odd durations (Shorts / multi-hour streams).
    let mut good_dur = Vec::new();
    let mut fallback_dur = Vec::new();
    for tr in candidates {
        if seen_refs.contains(&tr.reference) {
            continue;
        }
        if tr.duration_sec == 0.0 || (60.0..=720.0).contains(&tr.duration_sec) {
            good_dur.push(tr);
        } else {
            fallback_dur.push(tr);
        }
    }

    let ordered: Vec<TrackInfo> = good_dur.into_iter().chain(fallback_dur).collect();
    let mut picked = Vec::with_capacity(limit);
    let mut deferred = Vec::new();

    for tr in ordered {
        if picked.len() >= limit {
            break;
        }
        if !seen_refs.insert(tr.reference.clone()) {
            continue;
        }
        let toks = normalized_title_tokens(&tr.title);
        if seen_titles
            .iter()
            .any(|prev| is_near_duplicate_title(&toks, prev))
        {
            continue;
        }
        let akey = tr.artist.trim().to_ascii_lowercase();
        let count = artist_counts.get(&akey).copied().unwrap_or(0);
        let max_same = if !seed_artist.is_empty() && akey == seed_artist {
            3
        } else {
            2
        };
        if !akey.is_empty() && count >= max_same {
            deferred.push((tr, toks));
            continue;
        }
        artist_counts.insert(akey, count + 1);
        seen_titles.push(toks);
        picked.push(tr);
    }

    // Backfill only if strict diversity left fewer tracks than requested.
    for (tr, toks) in deferred {
        if picked.len() >= limit {
            break;
        }
        if !seen_titles
            .iter()
            .any(|prev| is_near_duplicate_title(&toks, prev))
        {
            seen_titles.push(toks);
            picked.push(tr);
        }
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::TrackSource;

    fn mk(id: &str, title: &str, artist: &str, dur: f64) -> TrackInfo {
        TrackInfo {
            source: TrackSource::YouTube,
            title: title.to_owned(),
            artist: artist.to_owned(),
            reference: format!("https://www.youtube.com/watch?v={id}"),
            duration_sec: dur,
            thumb_url: String::new(),
        }
    }

    #[test]
    fn filters_near_duplicate_lyrics_and_limits_artist_clustering() {
        let seed = mk(
            "seed0000001",
            "Do You Know (Official Video)",
            "Diljit",
            210.0,
        );
        let cands = vec![
            mk(
                "dup00000002",
                "Do You Know Lyrics Full Song HD",
                "LyricsHub",
                215.0,
            ),
            mk("short000003", "Cool Hook #shorts", "Creator", 25.0),
            mk("ok000000004", "Proper Patola", "Diljit", 200.0),
            mk("ok000000005", "Lahore", "Guru Randhawa", 218.0),
            mk("ok000000006", "High Rated Gabru", "Guru Randhawa", 224.0),
            mk("ok000000007", "Suit Suit", "Guru Randhawa", 205.0),
            mk("ok000000008", "Kala Chashma", "Badshah", 190.0),
        ];
        let out = rank_related_tracks(&seed, cands, &HashSet::new(), 4);
        assert_eq!(out.len(), 4);
        assert!(!out.iter().any(|t| t.title.contains("Lyrics")));
        assert!(!out.iter().any(|t| t.title.contains("shorts")));
        assert!(out.iter().any(|t| t.title == "Kala Chashma"));
        assert!(out.iter().filter(|t| t.artist == "Guru Randhawa").count() <= 2);
    }

    #[test]
    fn excludes_played_and_queued_references() {
        let seed = mk("seed0000001", "Song A", "Art A", 200.0);
        let mut exclude = HashSet::new();
        exclude.insert("https://www.youtube.com/watch?v=skip0000002".to_owned());
        let cands = vec![
            mk("skip0000002", "Song B", "Art B", 200.0),
            mk("keep0000003", "Song C", "Art C", 200.0),
        ];
        let out = rank_related_tracks(&seed, cands, &exclude, 5);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].title, "Song C");
    }
}
