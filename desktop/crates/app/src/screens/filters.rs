//! Sorting and filtering for library grids: what the user picked (`LibraryView`, saved per
//! library), how it becomes an `/Items` query, and the pages of the filter panel.

use jellyfin_client::{ItemFilterValues, ItemsQuery, SortOrder};
use serde::{Deserialize, Serialize};

/// What a grid lists, which decides the sort and filter choices on offer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibKind {
    Movies,
    Shows,
    #[default]
    Other,
}

impl LibKind {
    pub fn from_collection_type(t: &str) -> Self {
        match t {
            "movies" => Self::Movies,
            "tvshows" => Self::Shows,
            _ => Self::Other,
        }
    }
}

/// One way to sort.
pub struct SortOpt {
    pub key: &'static str,
    pub label: &'static str,
    /// Newest / highest first unless the user flips it.
    pub descending: bool,
    movies: bool,
    shows: bool,
}

const fn sort(key: &'static str, label: &'static str, descending: bool, movies: bool, shows: bool) -> SortOpt {
    SortOpt { key, label, descending, movies, shows }
}

pub const SORTS: &[SortOpt] = &[
    sort("name", "Name", false, true, true),
    sort("random", "Random", false, true, true),
    sort("rating", "Community rating", true, true, true),
    sort("critic", "Critic rating", true, true, false),
    sort("added", "Date added", true, true, true),
    sort("episode-added", "Date episode added", true, false, true),
    sort("played", "Date played", true, true, true),
    sort("parental", "Parental rating", false, true, true),
    sort("plays", "Play count", true, true, false),
    sort("release", "Release date", true, true, true),
    sort("runtime", "Runtime", false, true, false),
    sort("year", "Year", true, true, true),
];

pub fn sorts_for(kind: LibKind) -> Vec<&'static SortOpt> {
    SORTS
        .iter()
        .filter(|s| match kind {
            LibKind::Movies => s.movies,
            LibKind::Shows => s.shows,
            LibKind::Other => s.movies,
        })
        .collect()
}

fn sort_opt(key: &str) -> &'static SortOpt {
    SORTS.iter().find(|s| s.key == key).unwrap_or(&SORTS[0])
}

/// Server `sortBy` fields for a sort key.
fn sort_by(key: &str, kind: LibKind) -> Vec<String> {
    let fields: &[&str] = match key {
        "random" => &["Random"],
        "rating" => &["CommunityRating", "SortName"],
        "critic" => &["CriticRating", "SortName"],
        "added" => &["DateCreated", "SortName"],
        "episode-added" => &["DateLastContentAdded", "SortName"],
        "played" if kind == LibKind::Shows => &["SeriesDatePlayed", "SortName"],
        "played" => &["DatePlayed", "SortName"],
        "parental" => &["OfficialRating", "SortName"],
        "plays" => &["PlayCount", "SortName"],
        "release" => &["PremiereDate", "ProductionYear", "SortName"],
        "runtime" => &["Runtime", "SortName"],
        "year" => &["ProductionYear", "SortName"],
        _ => &["SortName"],
    };
    fields.iter().map(|f| f.to_string()).collect()
}

/// Watched-state filter: (key, label, server filter).
const SHOWS: &[(&str, &str, &str)] = &[
    ("", "All", ""),
    ("unwatched", "Unwatched", "IsUnplayed"),
    ("watched", "Watched", "IsPlayed"),
    ("resumable", "In progress", "IsResumable"),
];

const FEATURES: &[(&str, &str)] = &[
    ("subtitles", "Subtitles"),
    ("trailer", "Trailer"),
    ("extras", "Special features"),
    ("theme-song", "Theme song"),
    ("theme-video", "Theme video"),
];

const VIDEO: &[(&str, &str)] = &[
    ("", "Any"),
    ("4k", "4K"),
    ("hd", "HD"),
    ("sd", "SD"),
    ("3d", "3D"),
    ("bluray", "Blu-ray"),
    ("dvd", "DVD"),
];

const STATUS: &[(&str, &str)] = &[("Continuing", "Continuing"), ("Ended", "Ended"), ("Unreleased", "Not yet released")];

/// The user's sort and filters for one library.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct LibraryView {
    /// A `SORTS` key; empty for name.
    pub sort: String,
    pub descending: bool,
    /// A `SHOWS` key; empty for all.
    pub show: String,
    pub favourites: bool,
    pub genres: Vec<String>,
    pub years: Vec<i32>,
    pub ratings: Vec<String>,
    pub tags: Vec<String>,
    /// `FEATURES` keys; items must have all of them.
    pub features: Vec<String>,
    /// A `VIDEO` key; empty for any.
    pub video: String,
    /// Series status names.
    pub status: Vec<String>,
    /// "#", "A".."Z", or empty.
    pub letter: String,
}

impl LibraryView {
    pub fn sort_label(&self) -> &'static str {
        sort_opt(&self.sort).label
    }

    /// How many filters are on (sort doesn't count).
    pub fn active_filters(&self) -> usize {
        [
            !self.show.is_empty(),
            self.favourites,
            !self.genres.is_empty(),
            !self.years.is_empty(),
            !self.ratings.is_empty(),
            !self.tags.is_empty(),
            !self.features.is_empty(),
            !self.video.is_empty(),
            !self.status.is_empty(),
            !self.letter.is_empty(),
        ]
        .iter()
        .filter(|b| **b)
        .count()
    }

    pub fn clear_filters(&mut self) {
        *self = LibraryView { sort: std::mem::take(&mut self.sort), descending: self.descending, ..Default::default() };
    }

    /// Short description of the filters for the grid's subtitle, such as "Unwatched · Comedy".
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some((_, l, _)) = SHOWS.iter().find(|(k, ..)| *k == self.show && !k.is_empty()) {
            parts.push((*l).into());
        }
        if self.favourites {
            parts.push("Favourites".into());
        }
        let list = |v: &[String]| match v.len() {
            0 => None,
            1 => Some(v[0].clone()),
            n => Some(format!("{} +{}", v[0], n - 1)),
        };
        parts.extend(list(&self.genres));
        parts.extend(list(&self.years.iter().map(|y| y.to_string()).collect::<Vec<_>>()));
        parts.extend(list(&self.ratings));
        parts.extend(list(&self.tags));
        parts.extend(list(&self.features.iter().map(|f| label_of(FEATURES, f).to_string()).collect::<Vec<_>>()));
        if !self.video.is_empty() {
            parts.push(label_of(VIDEO, &self.video).into());
        }
        parts.extend(list(&self.status.iter().map(|f| label_of(STATUS, f).to_string()).collect::<Vec<_>>()));
        if !self.letter.is_empty() {
            parts.push(format!("Starts with {}", self.letter));
        }
        parts.join(" · ")
    }

    /// Puts the sort and filters into a query (keeping its parent, types, paging).
    pub fn apply(&self, q: &mut ItemsQuery, kind: LibKind) {
        let key = if self.sort.is_empty() { "name" } else { self.sort.as_str() };
        q.sort_by = sort_by(key, kind);
        q.sort_order = Some(if self.descending { SortOrder::Descending } else { SortOrder::Ascending });
        q.filters.clear();
        if let Some((.., f)) = SHOWS.iter().find(|(k, ..)| *k == self.show && !k.is_empty()) {
            q.filters.push((*f).into());
        }
        if self.favourites {
            q.filters.push("IsFavorite".into());
        }
        q.genres = self.genres.clone();
        q.years = self.years.clone();
        q.official_ratings = self.ratings.clone();
        q.tags = self.tags.clone();
        let has = |k: &str| self.features.iter().any(|f| f == k).then_some(true);
        q.has_subtitles = has("subtitles");
        q.has_trailer = has("trailer");
        q.has_special_feature = has("extras");
        q.has_theme_song = has("theme-song");
        q.has_theme_video = has("theme-video");
        q.is_4k = (self.video == "4k").then_some(true);
        q.is_hd = match self.video.as_str() {
            "hd" => Some(true),
            "sd" => Some(false),
            _ => None,
        };
        q.is_3d = (self.video == "3d").then_some(true);
        q.video_types = match self.video.as_str() {
            "bluray" => vec!["BluRay".into()],
            "dvd" => vec!["Dvd".into()],
            _ => Vec::new(),
        };
        q.series_status = if kind == LibKind::Shows { self.status.clone() } else { Vec::new() };
        q.name_starts_with = None;
        q.name_less_than = None;
        match self.letter.as_str() {
            "" => {}
            "#" => q.name_less_than = Some("A".into()),
            l => q.name_starts_with = Some(l.into()),
        }
    }
}

fn label_of<'a>(list: &'a [(&'a str, &'a str)], key: &'a str) -> &'a str {
    list.iter().find(|(k, _)| *k == key).map(|(_, l)| *l).unwrap_or(key)
}

/// A page of the filter panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Top,
    Sort,
    Show,
    Genres,
    Years,
    Ratings,
    Tags,
    Features,
    Video,
    Status,
    Letter,
}

/// What a row of the top page does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopRow {
    Open(Page),
    Order,
    Favourites,
    Reset,
}

/// A row as the panel shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub label: String,
    pub detail: String,
    pub value: String,
    pub selected: bool,
    pub more: bool,
}

pub fn top_rows(view: &LibraryView, kind: LibKind, values: &ItemFilterValues) -> Vec<(TopRow, Row)> {
    let any = |v: String| if v.is_empty() { "Any".to_string() } else { v };
    let join = |v: &[String]| match v.len() {
        0 => String::new(),
        1 => v[0].clone(),
        n => format!("{} +{}", v[0], n - 1),
    };
    let open = |page, label: &str, value: String| (TopRow::Open(page), Row { label: label.into(), value, more: true, ..Default::default() });
    let mut rows = vec![
        open(Page::Sort, "Sort by", view.sort_label().into()),
        (
            TopRow::Order,
            Row {
                label: "Order".into(),
                value: order_label(view).into(),
                detail: "Select to reverse".into(),
                ..Default::default()
            },
        ),
        open(Page::Show, "Show", show_label(&view.show).into()),
        (TopRow::Favourites, Row { label: "Favourites only".into(), selected: view.favourites, ..Default::default() }),
        open(Page::Genres, "Genres", any(join(&view.genres))),
        open(Page::Years, "Years", any(join(&view.years.iter().map(|y| y.to_string()).collect::<Vec<_>>()))),
        open(Page::Ratings, "Parental rating", any(join(&view.ratings))),
    ];
    if !values.tags.is_empty() || !view.tags.is_empty() {
        rows.push(open(Page::Tags, "Tags", any(join(&view.tags))));
    }
    rows.push(open(
        Page::Features,
        "Features",
        any(join(&view.features.iter().map(|f| label_of(FEATURES, f).to_string()).collect::<Vec<_>>())),
    ));
    rows.push(open(Page::Video, "Video", label_of(VIDEO, &view.video).into()));
    if kind == LibKind::Shows {
        rows.push(open(
            Page::Status,
            "Series status",
            any(join(&view.status.iter().map(|s| label_of(STATUS, s).to_string()).collect::<Vec<_>>())),
        ));
    }
    rows.push(open(Page::Letter, "Starts with", any(view.letter.clone())));
    if view.active_filters() > 0 {
        rows.push((TopRow::Reset, Row { label: "Clear all filters".into(), ..Default::default() }));
    }
    rows
}

fn show_label(key: &str) -> &'static str {
    SHOWS.iter().find(|(k, ..)| *k == key).map(|(_, l, _)| *l).unwrap_or("All")
}

pub fn order_label(view: &LibraryView) -> &'static str {
    let key = if view.sort.is_empty() { "name" } else { view.sort.as_str() };
    match (key, view.descending) {
        ("name" | "parental", false) => "A → Z",
        ("name" | "parental", true) => "Z → A",
        ("added" | "episode-added" | "played" | "release" | "year", true) => "Newest first",
        ("added" | "episode-added" | "played" | "release" | "year", false) => "Oldest first",
        ("runtime", false) => "Shortest first",
        ("runtime", true) => "Longest first",
        (_, true) => "Highest first",
        (_, false) => "Lowest first",
    }
}

/// Choices on a sub-page: (label, selected). Multi-choice pages start with "Any".
pub fn page_rows(page: Page, view: &LibraryView, kind: LibKind, values: &ItemFilterValues) -> Vec<Row> {
    let row = |label: &str, selected: bool| Row { label: label.into(), selected, ..Default::default() };
    let multi = |all: Vec<String>, chosen: &[String]| {
        let mut out = vec![row("Any", chosen.is_empty())];
        // Keep chosen values even if the server no longer lists them, so they can be cleared.
        let mut all = all;
        for c in chosen {
            if !all.contains(c) {
                all.push(c.clone());
            }
        }
        out.extend(all.iter().map(|v| row(v, chosen.contains(v))));
        out
    };
    match page {
        Page::Top => Vec::new(),
        Page::Sort => sorts_for(kind)
            .into_iter()
            .map(|s| row(s.label, s.key == view.sort || (view.sort.is_empty() && s.key == "name")))
            .collect(),
        Page::Show => SHOWS
            .iter()
            .filter(|(k, ..)| !(kind == LibKind::Shows && *k == "resumable"))
            .map(|(k, l, _)| row(l, *k == view.show))
            .collect(),
        Page::Genres => multi(values.genres.clone(), &view.genres),
        Page::Years => {
            let mut years = values.years.clone();
            years.sort_unstable_by(|a, b| b.cmp(a));
            multi(years.iter().map(|y| y.to_string()).collect(), &view.years.iter().map(|y| y.to_string()).collect::<Vec<_>>())
        }
        Page::Ratings => multi(values.official_ratings.clone(), &view.ratings),
        Page::Tags => multi(values.tags.clone(), &view.tags),
        Page::Features => {
            let mut out = vec![row("Any", view.features.is_empty())];
            out.extend(FEATURES.iter().map(|(k, l)| row(l, view.features.iter().any(|f| f == k))));
            out
        }
        Page::Video => VIDEO.iter().map(|(k, l)| row(l, *k == view.video)).collect(),
        Page::Status => {
            let mut out = vec![row("Any", view.status.is_empty())];
            out.extend(STATUS.iter().map(|(k, l)| row(l, view.status.iter().any(|s| s == k))));
            out
        }
        Page::Letter => {
            let mut out = vec![row("Any", view.letter.is_empty()), row("#", view.letter == "#")];
            out.extend(('A'..='Z').map(|c| row(&c.to_string(), view.letter == c.to_string())));
            out
        }
    }
}

pub fn page_title(page: Page) -> &'static str {
    match page {
        Page::Top => "Sort & filter",
        Page::Sort => "Sort by",
        Page::Show => "Show",
        Page::Genres => "Genres",
        Page::Years => "Years",
        Page::Ratings => "Parental rating",
        Page::Tags => "Tags",
        Page::Features => "Features",
        Page::Video => "Video",
        Page::Status => "Series status",
        Page::Letter => "Starts with",
    }
}

/// Multi-choice pages stay open after a pick; single-choice ones go back to the top page.
pub fn is_multi(page: Page) -> bool {
    matches!(page, Page::Genres | Page::Years | Page::Ratings | Page::Tags | Page::Features | Page::Status)
}

/// Applies the pick of row `i` on `page`. Returns false if nothing changed.
pub fn pick(page: Page, i: usize, view: &mut LibraryView, kind: LibKind, values: &ItemFilterValues) -> bool {
    let rows = page_rows(page, view, kind, values);
    let Some(row) = rows.get(i) else { return false };
    let label = row.label.clone();
    let before = view.clone();
    let toggle = |list: &mut Vec<String>, v: String| {
        if let Some(p) = list.iter().position(|x| *x == v) {
            list.remove(p);
        } else {
            list.push(v);
        }
    };
    match page {
        Page::Top => {}
        Page::Sort => {
            if let Some(s) = sorts_for(kind).into_iter().find(|s| s.label == label)
                && view.sort != s.key
            {
                view.sort = s.key.into();
                view.descending = s.descending;
            }
        }
        Page::Show => {
            if let Some((k, ..)) = SHOWS.iter().find(|(_, l, _)| *l == label) {
                view.show = (*k).into();
            }
        }
        Page::Genres | Page::Ratings | Page::Tags => {
            let list = match page {
                Page::Genres => &mut view.genres,
                Page::Ratings => &mut view.ratings,
                _ => &mut view.tags,
            };
            if i == 0 { list.clear() } else { toggle(list, label) }
        }
        Page::Years => {
            if i == 0 {
                view.years.clear();
            } else if let Ok(y) = label.parse::<i32>() {
                if let Some(p) = view.years.iter().position(|x| *x == y) {
                    view.years.remove(p);
                } else {
                    view.years.push(y);
                }
            }
        }
        Page::Features => {
            if i == 0 {
                view.features.clear();
            } else if let Some((k, _)) = FEATURES.iter().find(|(_, l)| *l == label) {
                toggle(&mut view.features, (*k).into());
            }
        }
        Page::Video => {
            if let Some((k, _)) = VIDEO.iter().find(|(_, l)| *l == label) {
                view.video = (*k).into();
            }
        }
        Page::Status => {
            if i == 0 {
                view.status.clear();
            } else if let Some((k, _)) = STATUS.iter().find(|(_, l)| *l == label) {
                toggle(&mut view.status, (*k).into());
            }
        }
        Page::Letter => view.letter = if i == 0 { String::new() } else { label },
    }
    *view != before
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> ItemFilterValues {
        ItemFilterValues {
            genres: vec!["Comedy".into(), "Drama".into()],
            tags: vec![],
            official_ratings: vec!["G".into(), "PG".into()],
            years: vec![2001, 2020],
        }
    }

    #[test]
    fn default_view_sorts_by_name_without_filters() {
        let mut q = ItemsQuery::default();
        LibraryView::default().apply(&mut q, LibKind::Movies);
        assert_eq!(q.sort_by, vec!["SortName"]);
        assert_eq!(q.sort_order, Some(SortOrder::Ascending));
        assert!(q.filters.is_empty() && q.genres.is_empty() && q.is_hd.is_none());
    }

    #[test]
    fn picking_a_sort_uses_its_natural_order() {
        let mut v = LibraryView::default();
        let i = page_rows(Page::Sort, &v, LibKind::Movies, &values()).iter().position(|r| r.label == "Date added").unwrap();
        assert!(pick(Page::Sort, i, &mut v, LibKind::Movies, &values()));
        assert_eq!(v.sort, "added");
        assert!(v.descending);
        let mut q = ItemsQuery::default();
        v.apply(&mut q, LibKind::Movies);
        assert_eq!(q.sort_by, vec!["DateCreated", "SortName"]);
        assert_eq!(q.sort_order, Some(SortOrder::Descending));
    }

    #[test]
    fn multi_choice_toggles_and_any_clears() {
        let mut v = LibraryView::default();
        assert!(pick(Page::Genres, 1, &mut v, LibKind::Movies, &values()));
        assert!(pick(Page::Genres, 2, &mut v, LibKind::Movies, &values()));
        assert_eq!(v.genres, vec!["Comedy", "Drama"]);
        assert!(pick(Page::Genres, 1, &mut v, LibKind::Movies, &values()));
        assert_eq!(v.genres, vec!["Drama"]);
        assert!(pick(Page::Genres, 0, &mut v, LibKind::Movies, &values()));
        assert!(v.genres.is_empty());
        // Years list newest first.
        assert_eq!(page_rows(Page::Years, &v, LibKind::Movies, &values())[1].label, "2020");
    }

    #[test]
    fn filters_become_query_parameters() {
        let v = LibraryView {
            show: "unwatched".into(),
            favourites: true,
            features: vec!["subtitles".into()],
            video: "sd".into(),
            status: vec!["Ended".into()],
            letter: "#".into(),
            years: vec![2001],
            ..Default::default()
        };
        assert_eq!(v.active_filters(), 7);
        let mut q = ItemsQuery::default();
        v.apply(&mut q, LibKind::Shows);
        assert_eq!(q.filters, vec!["IsUnplayed", "IsFavorite"]);
        assert_eq!(q.has_subtitles, Some(true));
        assert_eq!(q.is_hd, Some(false));
        assert_eq!(q.series_status, vec!["Ended"]);
        assert_eq!(q.name_less_than.as_deref(), Some("A"));
        assert_eq!(q.years, vec![2001]);
        // Series status only applies to shows.
        v.apply(&mut q, LibKind::Movies);
        assert!(q.series_status.is_empty());
    }

    #[test]
    fn clear_keeps_the_sort() {
        let mut v = LibraryView { sort: "year".into(), descending: true, favourites: true, ..Default::default() };
        v.clear_filters();
        assert_eq!(v, LibraryView { sort: "year".into(), descending: true, ..Default::default() });
    }

    #[test]
    fn shows_have_no_in_progress_choice() {
        let rows = page_rows(Page::Show, &LibraryView::default(), LibKind::Shows, &values());
        assert!(!rows.iter().any(|r| r.label == "In progress"));
    }
}
