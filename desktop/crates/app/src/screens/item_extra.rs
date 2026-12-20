//! Rows under an item's details: Cast & crew (to a page of what each person is in),
//! Extras & trailers, More like this. Also the Trailer button and theme music.

use crate::app::App;
use crate::data::Media;
use crate::images::ImageKey;
use crate::{CardVm, ItemState, SectionVm};
use jellyfin_client::{ImageType, Item, ItemsQuery, Source};
use slint::{ComponentHandle, Image, ModelRc, VecModel};
use std::rc::Rc;

/// What a card in an item section opens.
#[derive(Clone, Debug)]
pub enum Entry {
    Person { id: String, name: String },
    Media(Box<Media>),
    /// A trailer on the web (played by mpv through yt-dlp).
    Web { url: String, name: String },
    /// A studio or network: its films and shows.
    Studio(Box<Media>),
}

pub struct Section {
    pub title: String,
    pub entries: Vec<Entry>,
    pub keys: Vec<Option<ImageKey>>,
    pub model: Rc<VecModel<CardVm>>,
    pub wide: bool,
    pub round: bool,
}

/// First zone number of the sections (0 buttons, 1 seasons, 2 episodes).
pub const FIRST_SECTION_ZONE: i32 = 3;

impl App {
    /// Builds Cast & crew from the item, then fetches extras, trailers and similar items.
    pub(crate) fn load_item_sections(&mut self, item: &Item) {
        let mut cast = Vec::new();
        let mut cast_keys = Vec::new();
        let mut cast_cards = Vec::new();
        for p in &item.people {
            let (Some(id), Some(name)) = (p.id.clone(), p.name.clone()) else { continue };
            let key = p.primary_image_tag.as_deref().map(|t| crate::app::key(&id, ImageType::Primary, Some(t), 300));
            let img = key.as_ref().and_then(|k| self.image(k));
            let role = match p.kind.as_deref() {
                Some("Actor" | "GuestStar") => p.role.clone().unwrap_or_default(),
                Some(k) => k.to_string(),
                None => String::new(),
            };
            cast_cards.push(CardVm {
                id: id.clone().into(),
                title: name.clone().into(),
                subtitle: role.into(),
                has_image: img.is_some(),
                image: img.unwrap_or_default(),
                ..Default::default()
            });
            cast_keys.push(key);
            cast.push(Entry::Person { id, name });
        }
        let mut sections = Vec::new();
        if !cast.is_empty() {
            sections.push(Section {
                title: "Cast & crew".into(),
                entries: cast,
                keys: cast_keys,
                model: Rc::new(VecModel::from(cast_cards)),
                wide: false,
                round: true,
            });
        }
        self.item.sections = sections;
        self.item.remote_trailers = item
            .remote_trailers
            .iter()
            .filter_map(|t| Some(Entry::Web { url: t.url.clone()?, name: t.name.clone().unwrap_or_else(|| "Trailer".into()) }))
            .collect();
        self.sync_item_sections();
        self.add_studio_section(item);

        let Some(client) = self.client.clone() else { return };
        let id = item.id.clone();
        let has_extras = item.special_feature_count.unwrap_or(0) > 0;
        let has_trailers = item.local_trailer_count.unwrap_or(0) > 0;
        self.spawn_for_screen(
            async move {
                let (trailers, extras, similar) = tokio::join!(
                    async { if has_trailers { client.local_trailers(&id).await.unwrap_or_default() } else { Vec::new() } },
                    async { if has_extras { client.special_features(&id).await.unwrap_or_default() } else { Vec::new() } },
                    client.similar(&id, 20, Source::Network),
                );
                (trailers, extras, similar.unwrap_or_default())
            },
            |app, (trailers, extras, similar)| {
                app.item.local_trailers = trailers.iter().map(Media::from).collect();
                let mut entries: Vec<Entry> = app.item.local_trailers.iter().cloned().map(|m| Entry::Media(Box::new(m))).collect();
                entries.extend(app.item.remote_trailers.iter().cloned());
                entries.extend(extras.iter().map(|i| Entry::Media(Box::new(Media::from(i)))));
                if !entries.is_empty() {
                    app.add_section("Extras & trailers", entries, true);
                }
                if !similar.is_empty() {
                    app.add_section("More like this", similar.iter().map(|i| Entry::Media(Box::new(Media::from(i)))).collect(), false);
                }
                app.refresh_item_buttons();
            },
        );
    }

    /// The item's studios or networks as logo cards.
    fn add_studio_section(&mut self, item: &Item) {
        let studios: Vec<Media> = item
            .studios
            .iter()
            .filter_map(|s| Some(Media { id: s.id.clone()?, name: s.name.clone()?, kind: "Studio".into(), ..Default::default() }))
            .collect();
        if studios.is_empty() {
            return;
        }
        let series = item.item_type.as_deref() == Some("Series");
        let title = match (series, studios.len()) {
            (true, 1) => "Network",
            (true, _) => "Networks",
            (false, 1) => "Studio",
            (false, _) => "Studios",
        };
        let item_id = item.id.clone();
        self.with_studio_art(move |app, _| {
            // Still the same page?
            if app.screen != crate::Screen::Item
                || app.item.media.as_ref().is_none_or(|m| m.id != item_id)
                || app.item.sections.iter().any(|s| s.title == title)
            {
                return;
            }
            app.add_section(title, studios.into_iter().map(|m| Entry::Studio(Box::new(m))).collect(), true);
        });
    }

    fn add_section(&mut self, title: &str, entries: Vec<Entry>, wide: bool) {
        let mut cards = Vec::new();
        let mut keys = Vec::new();
        let backdrop = self.item.media.as_ref().and_then(|m| m.backdrop_key(560));
        for e in &entries {
            match e {
                Entry::Media(m) => {
                    let (mut c, mut k) = self.card(m, wide);
                    if wide && k.is_none() {
                        // Extras rarely have art of their own: use the film's.
                        k = backdrop.clone();
                        if let Some(img) = k.as_ref().and_then(|k| self.image(k)) {
                            c.image = img;
                            c.has_image = true;
                        }
                    }
                    if wide {
                        c.title = m.name.clone().into();
                        c.subtitle = extra_label(m).into();
                    }
                    cards.push(c);
                    keys.push(k);
                }
                Entry::Web { name, .. } => {
                    let img = backdrop.as_ref().and_then(|k| self.image(k));
                    cards.push(CardVm {
                        title: name.clone().into(),
                        subtitle: "Trailer · online".into(),
                        has_image: img.is_some(),
                        image: img.unwrap_or_default(),
                        ..Default::default()
                    });
                    keys.push(backdrop.clone());
                }
                Entry::Studio(m) => {
                    let (c, k) = self.studio_card(m, true);
                    cards.push(c);
                    keys.push(k);
                }
                Entry::Person { .. } => {}
            }
        }
        self.item.sections.push(Section {
            title: title.into(),
            entries,
            keys,
            model: Rc::new(VecModel::from(cards)),
            wide,
            round: false,
        });
        self.sync_item_sections();
    }

    pub(crate) fn sync_item_sections(&self) {
        let Some(ui) = self.ui() else { return };
        let s = ui.global::<ItemState>();
        let vms: Vec<SectionVm> = self
            .item
            .sections
            .iter()
            .map(|x| SectionVm {
                title: x.title.clone().into(),
                cards: ModelRc::from(x.model.clone()),
                wide: x.wide,
                round: x.round,
            })
            .collect();
        s.set_sections(ModelRc::new(VecModel::from(vms)));
    }

    pub(crate) fn item_sections_image_arrived(&mut self, key: &ImageKey, img: &Image) {
        for sec in &self.item.sections {
            App::patch_cards(&sec.model, &sec.keys, key, img);
        }
    }

    /// Select on a section card.
    pub(crate) fn item_section_activate(&mut self, section: usize, i: usize) {
        let Some(e) = self.item.sections.get(section).and_then(|s| s.entries.get(i)).cloned() else { return };
        match e {
            Entry::Person { id, name } => self.open_person(&id, &name),
            Entry::Media(m) if m.kind == "Trailer" || m.is_playable() && section_is_extras(self, section) => {
                self.play_media(&m, false, Vec::new())
            }
            Entry::Media(m) => self.open_item(&m),
            Entry::Web { url, name } => self.play_web(&url, &name),
            Entry::Studio(m) => self.open_studio(&m.id, &m.name, None),
        }
    }

    /// Trailer button: the first trailer file, else the first web trailer.
    pub(crate) fn play_trailer(&mut self) {
        if let Some(t) = self.item.local_trailers.first().cloned() {
            return self.play_media(&t, false, Vec::new());
        }
        if let Some(Entry::Web { url, name }) = self.item.remote_trailers.first().cloned() {
            self.play_web(&url, &name);
        }
    }

    pub(crate) fn has_trailer(&self) -> bool {
        !self.item.local_trailers.is_empty() || !self.item.remote_trailers.is_empty()
    }

    /// A page of the films and shows someone is in.
    pub fn open_person(&mut self, id: &str, name: &str) {
        let query = ItemsQuery {
            recursive: true,
            include_item_types: vec!["Movie".into(), "Series".into()],
            person_ids: vec![id.to_string()],
            sort_by: vec!["PremiereDate".into(), "ProductionYear".into(), "SortName".into()],
            sort_order: Some(jellyfin_client::SortOrder::Descending),
            limit: Some(200),
            ..Default::default()
        };
        self.open_query_grid(name.to_string(), query);
    }

    // ------------------------------------------------------------ theme music

    /// Plays the item's theme song quietly, if the setting is on.
    pub(crate) fn start_theme_music(&mut self, item_id: &str) {
        if !self.settings.theme_music {
            return;
        }
        let Some(client) = self.client.clone() else { return };
        let id = item_id.to_string();
        self.spawn_for_screen(
            async move {
                let songs = client.theme_songs(&id).await.ok()?;
                client.audio_stream_url(&songs.first()?.id).ok()
            },
            |app, url| {
                let Some(url) = url else { return };
                if app.theme_player.is_none() {
                    app.theme_player = player::ThemePlayer::new(&app.settings.audio.device).ok();
                }
                if let Some(t) = &app.theme_player {
                    let _ = t.play(&url, 35.0);
                }
            },
        );
    }

    pub(crate) fn stop_theme_music(&mut self) {
        if let Some(t) = &self.theme_player {
            t.stop();
        }
    }
}

fn section_is_extras(app: &App, section: usize) -> bool {
    app.item.sections.get(section).is_some_and(|s| s.title.starts_with("Extras"))
}

/// "Behind the scenes", "Trailer", "Deleted scene" for an extra.
fn extra_label(m: &Media) -> String {
    let kind = match m.extra_type.as_str() {
        "BehindTheScenes" => "Behind the scenes",
        "DeletedScene" => "Deleted scene",
        "Featurette" => "Featurette",
        "Interview" => "Interview",
        "Scene" => "Scene",
        "Short" => "Short",
        "Sample" => "Sample",
        "Clip" => "Clip",
        "Trailer" => "Trailer",
        _ if m.kind == "Trailer" => "Trailer",
        _ => "Extra",
    };
    match m.runtime {
        Some(r) => format!("{kind} · {}", crate::app::format_runtime(r)),
        None => kind.into(),
    }
}
