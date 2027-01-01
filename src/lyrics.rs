//! Lyrics from lrclib.net. Only runs when "Lyrics" is turned on, and only talks to that host.

use crate::post::{News, Post};
use engine::lrclib::{self, LrclibRecord, TrackQuery};
pub use engine::lrc::Lyrics;
use std::sync::mpsc::Receiver;

pub struct Job {
    pub key: String,
    pub track: TrackQuery,
    pub browser: bool,
}

pub fn run(rx: Receiver<Job>, post: Post) {
    while let Ok(mut job) = rx.recv() {
        // Songs skipped in quick succession: looking up the last one is enough.
        while let Ok(newer) = rx.try_recv() {
            job = newer;
        }
        let found = find(&job);
        post.send(News::Lyrics(job.key, found));
    }
}

fn find(job: &Job) -> Option<Lyrics> {
    let q = lrclib::normalize_query(&job.track);
    let usable = |r: &LrclibRecord| r.has_full_synced() && lrclib::timing_fits(r.duration, q.duration_s);
    let parse = |r: LrclibRecord| r.synced_lyrics.as_deref().map(engine::lrc::parse_lrc);
    if let Some(r) = get(&lrclib::get_url(&q)).and_then(|t| lrclib::parse_get(&t).ok()).filter(usable) {
        return parse(r);
    }
    let mut tries = vec![q.clone()];
    if job.browser {
        tries.extend(lrclib::title_guesses(&job.track));
    }
    for t in tries {
        let ask = TrackQuery { artist: lrclib::primary_artist(&t.artist), ..t.clone() };
        let Some(text) = get(&lrclib::search_url(&ask)) else { continue };
        let Ok(all) = lrclib::parse_search(&text) else { continue };
        if let Some(r) = lrclib::best_match(&all, &t).filter(|r| usable(r)) {
            return parse(r.clone());
        }
    }
    None
}

fn get(url: &str) -> Option<String> {
    crate::net::get("lrclib.net", url.strip_prefix("https://lrclib.net")?)
}
