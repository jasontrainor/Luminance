//! Episodes by theme: every Christmas (or Halloween, wedding, …) episode of every show in a
//! library, in one grid. Jellyfin has no such tag, so episodes are matched on their title and
//! story, with the air date as supporting evidence: words like "Christmas" count anywhere,
//! looser ones ("holiday", "ghost") only when the episode first aired at that time of year.
//! "Search episode stories" does the same for any word.
//!
//! A library's episodes are fetched once per session (titles, stories and air dates only)
//! and matched here, so trying another theme is instant.

use crate::app::App;
use crate::data::Media;
use crate::screens::livetv::CustomGrid;
use crate::ChoiceVm;
use jellyfin_client::{Item, ItemsQuery, Source};
use std::sync::Arc;

/// A span of the year, (month, day) to (month, day); it may wrap past the year's end.
type DayRange = ((u32, u32), (u32, u32));

/// A theme: words that mark it anywhere, words that only count in its season, and its season
/// as (month, day) ranges, which may wrap past the year's end.
pub struct Theme {
    pub key: &'static str,
    pub label: &'static str,
    strong: &'static [&'static str],
    seasonal: &'static [&'static str],
    season: &'static [DayRange],
}

pub const THEMES: &[Theme] = &[
    Theme {
        key: "christmas",
        label: "Christmas",
        strong: &[
            "christmas", "xmas", "x-mas", "santa", "yuletide", "yule log", "mistletoe", "reindeer", "nativity",
            "hanukkah", "chanukah", "kwanzaa", "scrooge", "secret santa", "eggnog", "north pole", "noel",
            "christmas eve", "twelve days", "advent calendar", "gingerbread", "stocking",
        ],
        seasonal: &["holiday", "holidays", "festive", "snowman", "carol", "carols", "presents", "tree", "elf", "sleigh", "snow"],
        season: &[((11, 25), (12, 31))],
    },
    Theme {
        key: "halloween",
        label: "Halloween",
        strong: &["halloween", "trick or treat", "trick-or-treat", "jack-o'-lantern", "jack o'lantern", "all hallows", "day of the dead"],
        seasonal: &["costume", "costumes", "haunted", "ghost", "ghosts", "pumpkin", "witch", "spooky", "zombie", "vampire", "monster"],
        season: &[((10, 15), (11, 2))],
    },
    Theme {
        key: "thanksgiving",
        label: "Thanksgiving",
        strong: &["thanksgiving", "friendsgiving"],
        seasonal: &["turkey", "pilgrim", "pilgrims", "parade", "pie", "family dinner"],
        season: &[((11, 15), (11, 30))],
    },
    Theme {
        key: "newyear",
        label: "New Year",
        strong: &["new year's", "new years", "new year", "auld lang syne", "hogmanay"],
        seasonal: &["countdown", "midnight", "resolution", "resolutions", "party"],
        season: &[((12, 26), (1, 3))],
    },
    Theme {
        key: "valentines",
        label: "Valentine's Day",
        strong: &["valentine", "valentine's", "valentines"],
        seasonal: &["cupid", "romantic", "date night", "anniversary"],
        season: &[((2, 5), (2, 16))],
    },
    Theme {
        key: "easter",
        label: "Easter",
        strong: &["easter", "egg hunt", "passover"],
        seasonal: &["bunny", "eggs", "chocolate"],
        season: &[((3, 20), (4, 28))],
    },
    Theme {
        key: "weddings",
        label: "Weddings",
        strong: &["wedding", "weddings", "bride", "groom", "best man", "bridesmaid", "bachelor party", "bachelorette", "elope", "eloped", "vows"],
        seasonal: &[],
        season: &[],
    },
    Theme {
        key: "birthdays",
        label: "Birthdays",
        strong: &["birthday", "birthdays", "surprise party"],
        seasonal: &[],
        season: &[],
    },
];

/// What the theme grid shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThemeScope {
    pub library_id: Option<String>,
    /// A key from [`THEMES`], or "" for `words`.
    pub theme: String,
    /// "Search episode stories": the typed words.
    pub words: String,
}

/// An episode, reduced to what matching needs.
/// One episode's text, for matching (the full item is fetched only for matches).
#[derive(Clone, Debug)]
pub struct Episode {
    id: String,
    title: String,
    story: String,
    /// (month, day) it first aired.
    aired: Option<(u32, u32)>,
    order: (String, i32, i32),
}

impl Episode {
    fn from_item(i: &Item) -> Episode {
        let aired = i.premiere_date.as_deref().and_then(|d| {
            let mut p = d.get(5..10)?.split('-');
            Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?))
        });
        Episode {
            id: i.id.clone(),
            title: i.name.clone().unwrap_or_default().to_lowercase(),
            story: i.overview.clone().unwrap_or_default().to_lowercase(),
            aired,
            order: (
                i.series_name.clone().unwrap_or_default().to_lowercase(),
                i.parent_index_number.unwrap_or(0),
                i.index_number.unwrap_or(0),
            ),
        }
    }
}

/// `word` appears in `text` as a whole word or phrase (not inside another word).
fn has_word(text: &str, word: &str) -> bool {
    let mut from = 0;
    while let Some(at) = text[from..].find(word) {
        let start = from + at;
        let end = start + word.len();
        let before = text[..start].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        // Plurals and possessives still count: "Santas", "Santa's".
        let rest = &text[end..];
        let after = rest.chars().next().is_none_or(|c| !c.is_alphanumeric())
            || (rest.starts_with('s') && rest[1..].chars().next().is_none_or(|c| !c.is_alphanumeric()));
        if before && after {
            return true;
        }
        from = start + word.len().max(1);
        if from >= text.len() {
            break;
        }
    }
    false
}

fn in_season(aired: Option<(u32, u32)>, season: &[DayRange]) -> bool {
    let Some(d) = aired else { return false };
    season.iter().any(|&(from, to)| if from <= to { from <= d && d <= to } else { d >= from || d <= to })
}

/// How strongly an episode belongs to a theme: 0 = not at all; title beats story beats date.
pub fn score(ep: &Episode, theme: &Theme) -> u32 {
    let strong = if theme.strong.iter().any(|w| has_word(&ep.title, w)) {
        100
    } else if theme.strong.iter().any(|w| has_word(&ep.story, w)) {
        40
    } else {
        0
    };
    if !in_season(ep.aired, theme.season) {
        return strong;
    }
    // In season: loose words count too, but on their own only in the title ("The Holiday Party").
    let loose_title = theme.seasonal.iter().any(|w| has_word(&ep.title, w));
    let loose_story = theme.seasonal.iter().any(|w| has_word(&ep.story, w));
    match (strong, loose_title, loose_story) {
        (0, false, _) => 0,
        (0, true, _) => 40,
        (s, true, _) | (s, _, true) => s + 30,
        (s, false, false) => s + 10,
    }
}

/// A typed word without its ending, so "dressed" also finds "dresses" and "dressing".
fn stem(word: &str) -> &str {
    for end in ["ing", "ed", "es", "s"] {
        if let Some(s) = word.strip_suffix(end)
            && s.chars().count() >= 3
        {
            return s;
        }
    }
    word
}

/// A word in `text` that starts with `stem` (and starts where a word starts).
fn has_stem(text: &str, stem: &str) -> bool {
    text.match_indices(stem).any(|(at, _)| text[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric()))
}

/// Episodes matching typed words: all of them, in the title or the story.
fn words_match(ep: &Episode, words: &str) -> u32 {
    let words: Vec<String> = words.split_whitespace().map(|w| w.to_lowercase()).collect();
    if words.is_empty() {
        return 0;
    }
    let phrase = words.join(" ");
    if has_word(&ep.title, &phrase) {
        100
    } else if words.iter().all(|w| {
        let w = stem(w);
        has_stem(&ep.title, w) || has_stem(&ep.story, w)
    }) {
        40
    } else {
        0
    }
}

/// The matching episodes, best first within each show, shows in name order.
/// The ids of the matching episodes, by show, season and episode.
pub fn matches(episodes: &[Episode], scope: &ThemeScope) -> Vec<String> {
    let theme = THEMES.iter().find(|t| t.key == scope.theme);
    let mut found: Vec<&Episode> = episodes
        .iter()
        .filter(|e| match theme {
            Some(t) => score(e, t) > 0,
            None => words_match(e, &scope.words) > 0,
        })
        .collect();
    found.sort_by(|a, b| a.order.cmp(&b.order));
    found.into_iter().map(|e| e.id.clone()).collect()
}

impl App {
    /// The list of themes, from a show library's toolbar (or the theme grid's).
    pub(crate) fn open_theme_picker(&mut self) {
        let library_id = match self.grid.custom {
            Some(CustomGrid::Themes) => self.grid.themes.library_id.clone(),
            _ => self.grid.view_key.clone(),
        };
        let mut choices: Vec<ChoiceVm> = THEMES
            .iter()
            .map(|t| ChoiceVm { label: t.label.into(), selected: self.grid.themes.theme == t.key, ..Default::default() })
            .collect();
        choices.push(ChoiceVm {
            label: "Search episode stories…".into(),
            detail: "Any word, in every show's episode titles and stories".into(),
            ..Default::default()
        });
        self.open_picker(
            crate::picker::Purpose::EpisodeThemes { library_id },
            "Episodes by theme",
            "From every show: matched on titles, stories and when they first aired",
            choices,
        );
    }

    pub(crate) fn theme_chosen(&mut self, library_id: Option<String>, i: usize) {
        match THEMES.get(i) {
            Some(t) => self.open_themes(ThemeScope { library_id, theme: t.key.into(), words: String::new() }),
            None => {
                self.pending_theme_library = Some(library_id);
                self.theme_words.clear();
                self.osk_open(crate::osk::OskTarget::ThemeWords);
            }
        }
    }

    /// The words for "Search episode stories" were typed.
    pub(crate) fn theme_words_typed(&mut self) {
        let words = self.theme_words.trim().to_string();
        let Some(library_id) = self.pending_theme_library.take() else { return };
        if !words.is_empty() {
            self.open_themes(ThemeScope { library_id, theme: String::new(), words });
        }
    }

    fn open_themes(&mut self, scope: ThemeScope) {
        let label = THEMES.iter().find(|t| t.key == scope.theme).map(|t| format!("{} episodes", t.label));
        let what = label.unwrap_or_else(|| format!("Episodes about \u{201c}{}\u{201d}", scope.words));
        let title = match self.libraries.iter().find(|l| Some(&l.id) == scope.library_id.as_ref()) {
            Some(l) => format!("{} · {what}", l.name),
            None => what,
        };
        // Another theme replaces the theme grid rather than piling up on it.
        let replace = self.grid.custom == Some(CustomGrid::Themes) && self.screen == crate::Screen::Grid;
        self.start_grid(title, ItemsQuery::default(), false);
        self.grid.custom = Some(CustomGrid::Themes);
        self.grid.keep_order = true;
        self.grid.themes = scope;
        self.grid.empty_text = Some("No episodes found. Episodes are matched on their titles, stories and air dates.".into());
        self.sync_grid(true);
        self.show(crate::Screen::Grid, !replace);
        self.load_custom_grid();
    }

    /// Fetches the library's episodes (once per session), then matches.
    pub(crate) fn load_themes(&mut self) {
        let scope = self.grid.themes.clone();
        let key = scope.library_id.clone().unwrap_or_default();
        let Some(client) = self.client.clone() else { return };
        let known = self.episode_index.get(&key).cloned();
        self.grid.loading = true;
        self.grid.query_gen += 1;
        let gen_ = self.grid.query_gen;
        self.spawn_for_screen(
            async move {
                // Every episode's text, once per session: tens of thousands of episodes, so a
                // lean query (no images, no disk cache) in big pages.
                let index = match known {
                    Some(index) => index,
                    None => {
                        let mut all = Vec::new();
                        let mut start = 0;
                        loop {
                            let page = client.episode_texts(scope.library_id.as_deref(), start, INDEX_PAGE).await?;
                            let n = page.items.len() as u32;
                            all.extend(page.items.iter().map(Episode::from_item));
                            start += n;
                            if n == 0 || start >= page.total {
                                break;
                            }
                        }
                        Arc::new(all)
                    }
                };
                // Matching runs here, off the UI thread (slow on a TV with a big library).
                let ids = matches(&index, &scope);
                let mut found: std::collections::HashMap<String, Media> = std::collections::HashMap::new();
                for chunk in ids.chunks(200) {
                    let q = ItemsQuery { ids: chunk.to_vec(), limit: Some(chunk.len() as u32), ..Default::default() };
                    let page = client.items(&q, Source::Network).await?;
                    found.extend(page.items.iter().map(|i| (i.id.clone(), Media::from(i))));
                }
                let media: Vec<Media> = ids.iter().filter_map(|id| found.remove(id)).collect();
                Ok::<_, jellyfin_client::Error>((index, media))
            },
            move |app, r| {
                if app.grid.query_gen != gen_ {
                    return;
                }
                app.grid.loading = false;
                match r {
                    Ok((index, media)) => {
                        app.episode_index.insert(key, index);
                        app.show_theme_matches(media);
                    }
                    Err(e) => {
                        app.notify(format!("Couldn't load the episodes: {e}"));
                        app.sync_grid(false);
                    }
                }
            },
        );
    }

    fn show_theme_matches(&mut self, found: Vec<Media>) {
        self.grid.loading = false;
        self.grid.items.clear();
        self.grid.keys.clear();
        self.grid.model.set_vec(Vec::new());
        let n = found.len() as u32;
        self.append_grid(found, n);
        self.sync_grid(false);
    }
}

impl App {
    /// The episodes shown in the themes list on screen (or under the episode page opened
    /// from it), when `id` is one of them: what plays after it. The rest of the list in order,
    /// or every other episode shuffled.
    pub(crate) fn theme_queue_after(&self, id: &str) -> Vec<String> {
        let from_list = match self.screen {
            crate::Screen::Grid => true,
            crate::Screen::Item => self.history.last() == Some(&crate::Screen::Grid),
            _ => false,
        };
        if !from_list || self.grid.custom != Some(CustomGrid::Themes) {
            return Vec::new();
        }
        let ids: Vec<&str> = self.grid.items.iter().map(|m| m.id.as_str()).collect();
        let Some(at) = ids.iter().position(|i| *i == id) else { return Vec::new() };
        if self.settings.theme_shuffle {
            let mut rest: Vec<String> = ids.iter().filter(|i| **i != id).map(|i| i.to_string()).collect();
            shuffle(&mut rest);
            rest
        } else {
            ids[at + 1..].iter().map(|i| i.to_string()).collect()
        }
    }

    /// "Play all" / "Shuffle play" on a themes list.
    pub(crate) fn play_theme_list(&mut self) {
        let items = self.grid.items.clone();
        if items.is_empty() {
            return self.notify("Nothing here to play");
        }
        let first = if self.settings.theme_shuffle { random_below(items.len()) } else { 0 };
        // The rest follows through theme_queue_after (the list is on screen).
        self.play_media(&items[first], false, Vec::new());
    }
}

/// A number in `0..n` (n > 0), good enough for shuffling a play queue.
fn random_below(n: usize) -> usize {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0));
    (h.finish() % n as u64) as usize
}

/// Fisher–Yates.
fn shuffle<T>(v: &mut [T]) {
    for i in (1..v.len()).rev() {
        v.swap(i, random_below(i + 1));
    }
}

/// Episodes per request when reading every episode's text.
const INDEX_PAGE: u32 = 2500;

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(title: &str, story: &str, aired: Option<(u32, u32)>) -> Episode {
        Episode {
            id: String::new(),
            title: title.to_lowercase(),
            story: story.to_lowercase(),
            aired,
            order: (String::new(), 0, 0),
        }
    }
    fn theme(key: &str) -> &'static Theme {
        THEMES.iter().find(|t| t.key == key).unwrap()
    }

    #[test]
    fn whole_words() {
        assert!(has_word("a very merry christmas", "christmas"));
        assert!(has_word("santa's little helper", "santa"));
        assert!(has_word("the santas", "santa"));
        assert!(!has_word("santana plays", "santa"));
        assert!(!has_word("shelf life", "elf"));
        assert!(has_word("new year's eve", "new year's"));
    }

    #[test]
    fn christmas() {
        let x = theme("christmas");
        assert!(score(&ep("A Very Sunny Christmas", "", None), x) >= 100);
        assert!(score(&ep("The One with the Holiday Armadillo", "", Some((12, 14))), x) > 0);
        assert!(score(&ep("Episode 9", "Santa gets stuck in the chimney.", Some((6, 1))), x) > 0);
        // Seasonal words need the season, and then the title.
        assert_eq!(score(&ep("The Holiday", "", Some((7, 4))), x), 0);
        assert_eq!(score(&ep("Pilot", "They go on holiday.", Some((12, 20))), x), 0);
        assert_eq!(score(&ep("Pilot", "A quiet day.", Some((12, 20))), x), 0);
    }

    #[test]
    fn seasons_wrap() {
        assert!(in_season(Some((12, 31)), &[((12, 26), (1, 3))]));
        assert!(in_season(Some((1, 2)), &[((12, 26), (1, 3))]));
        assert!(!in_season(Some((1, 10)), &[((12, 26), (1, 3))]));
    }

    #[test]
    fn shuffle_keeps_everything() {
        let mut v: Vec<u32> = (0..50).collect();
        shuffle(&mut v);
        let mut sorted = v.clone();
        sorted.sort();
        assert_eq!(sorted, (0..50).collect::<Vec<_>>());
        assert!(random_below(1) == 0);
    }

    #[test]
    fn typed_words() {
        assert_eq!(words_match(&ep("Road Trip", "", None), "road trip"), 100);
        assert_eq!(words_match(&ep("Pilot", "They take a road trip to Vegas.", None), "road trip"), 40);
        assert_eq!(words_match(&ep("Pilot", "A trip to the shops.", None), "road trip"), 0);
        // Other forms of a word, but only at word starts.
        assert_eq!(words_match(&ep("Pilot", "Everyone dresses up.", None), "dressed up"), 40);
        assert_eq!(words_match(&ep("Pilot", "An address to the nation.", None), "dress"), 0);
    }
}
