//! Studios (film libraries) and Networks (show libraries): a page of logo cards per library,
//! each opening the films or shows from that studio. Item pages show theirs as a row too.
//!
//! Logos: the server's own studio picture if it has one, else the card from Jellyfin's public
//! artwork collection (matched by name), else just the name.

use crate::app::App;
use crate::data::Media;
use crate::images::ImageKey;
use crate::screens::filters::LibKind;
use crate::screens::livetv::CustomGrid;
use crate::CardVm;
use jellyfin_client::{ImageType, ItemsQuery, Source, StudioArt};
use std::sync::Arc;

/// `ImageKey::item_id` prefix for a picture on the web rather than on the server.
pub const WEB_IMAGE: &str = "web:";

/// The studio grid's library, and whether it lists networks (shows) or studios (films).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StudioScope {
    pub library_id: Option<String>,
    pub shows: bool,
}

impl StudioScope {
    fn item_types(&self) -> &'static [&'static str] {
        if self.shows { &["Series"] } else { &["Movie"] }
    }

    pub fn title(&self) -> &'static str {
        if self.shows { "Networks" } else { "Studios" }
    }
}

impl App {
    /// The artwork collection's name list, fetched once (then cached on disk).
    pub(crate) fn with_studio_art(&mut self, then: impl FnOnce(&mut App, Arc<StudioArt>) + Send + 'static) {
        if let Some(art) = self.studio_art.clone() {
            return then(self, art);
        }
        let Some(client) = self.client.clone() else { return };
        self.spawn(async move { client.studio_art().await }, move |app, r| {
            let art = Arc::new(r.unwrap_or_else(|e| {
                eprintln!("studio logos: {e}");
                StudioArt::default()
            }));
            if !art.is_empty() {
                app.studio_art = Some(art.clone());
            }
            then(app, art);
        });
    }

    /// The picture for a studio card: the server's, else the artwork collection's.
    pub(crate) fn studio_key(&self, m: &Media, width: u32) -> Option<ImageKey> {
        if let Some((id, tag, kind)) = &m.thumb {
            return Some(crate::app::key(id, *kind, Some(tag), width));
        }
        if let Some((id, tag)) = &m.primary {
            return Some(crate::app::key(id, ImageType::Primary, Some(tag), width));
        }
        let url = self.studio_art.as_ref()?.url_for(&m.name)?;
        Some(ImageKey { item_id: format!("{WEB_IMAGE}{url}"), kind: ImageType::Primary, tag: None, width })
    }

    /// A wide logo card for a studio or network.
    pub(crate) fn studio_card(&mut self, m: &Media, load: bool) -> (CardVm, Option<ImageKey>) {
        let key = self.studio_key(m, 560);
        let image = key.as_ref().and_then(|k| if load { self.image(k) } else { self.images.get(k) });
        (
            CardVm {
                id: m.id.clone().into(),
                title: m.name.clone().into(),
                has_image: image.is_some(),
                image: image.unwrap_or_default(),
                ..Default::default()
            },
            key,
        )
    }

    /// The Studios / Networks page of the library on screen.
    pub(crate) fn open_studios(&mut self) {
        let scope = StudioScope { library_id: self.grid.view_key.clone(), shows: self.grid.kind == LibKind::Shows };
        let title = match self.libraries.iter().find(|l| Some(&l.id) == scope.library_id.as_ref()) {
            Some(l) => format!("{} · {}", l.name, scope.title()),
            None => scope.title().to_string(),
        };
        self.start_grid(title, ItemsQuery::default(), false);
        self.grid.custom = Some(CustomGrid::Studios);
        self.grid.keep_order = true;
        self.grid.studios = scope;
        self.grid.empty_text = Some("The server lists no studios here".into());
        self.sync_grid(true);
        self.show(crate::Screen::Grid, true);
        self.load_custom_grid();
    }

    /// Loads the studios of the grid's library, with the logo list alongside.
    pub(crate) fn load_studios(&mut self) {
        let Some(client) = self.client.clone() else { return };
        let scope = self.grid.studios.clone();
        self.grid.loading = true;
        self.grid.query_gen += 1;
        let gen_ = self.grid.query_gen;
        self.with_studio_art(move |app, _| {
            if app.grid.query_gen != gen_ {
                return;
            }
            let types = scope.item_types();
            app.spawn_for_screen(
                async move { client.studios(scope.library_id.as_deref(), types, Source::Network).await },
                move |app, r| {
                    if app.grid.query_gen != gen_ {
                        return;
                    }
                    app.grid.loading = false;
                    match r {
                        Ok(items) => {
                            app.grid.items.clear();
                            app.grid.keys.clear();
                            app.grid.model.set_vec(Vec::new());
                            let n = items.len() as u32;
                            app.append_grid(items.iter().map(Media::from).collect(), n);
                        }
                        Err(e) => app.notify(format!("Couldn't load: {e}")),
                    }
                    app.sync_grid(false);
                },
            );
        });
    }

    /// The films or shows from one studio or network. `scope` limits it to a library.
    pub fn open_studio(&mut self, id: &str, name: &str, scope: Option<&StudioScope>) {
        let types = match scope {
            Some(s) => s.item_types().iter().map(|t| t.to_string()).collect(),
            None => vec!["Movie".into(), "Series".into()],
        };
        let query = ItemsQuery {
            parent_id: scope.and_then(|s| s.library_id.clone()),
            recursive: true,
            include_item_types: types,
            studio_ids: vec![id.to_string()],
            sort_by: vec!["SortName".into()],
            ..Default::default()
        };
        self.open_query_grid(name.to_string(), query);
    }

    /// Select on a card of the Studios / Networks page.
    pub(crate) fn studio_card_clicked(&mut self, i: usize) {
        if let Some(m) = self.grid.items.get(i).cloned() {
            let scope = self.grid.studios.clone();
            self.open_studio(&m.id, &m.name, Some(&scope));
        }
    }
}
