//! Navigation : barre latérale, recherche, tri et changement de vue.

use singalong_core::i18n::tr;
use singalong_core::library::SortKey;
use singalong_core::library::{album_label, artist_label};
use slint::SharedString;

use super::model_sync::sync_model;
use super::types::NavNode;
use super::types::View;
use super::App;
use crate::{NavItem, PlaylistItem};

impl App {
    pub(super) fn refresh_nav(&mut self) {
        let mut nodes = vec![NavNode::All];
        let mut items = vec![NavItem {
            kind: 0,
            label: tr("All tracks").into(),
            detail: self.lib.track_count().unwrap_or(0).to_string().into(),
            selected: self.view == View::All,
            expanded: false,
        }];
        let favorites = self.favorites.len().to_string();
        for (node, view, label, detail) in [
            (NavNode::Favorites, View::Favorites, tr("Favorites"), favorites),
            (NavNode::MostPlayed, View::MostPlayed, tr("Most played"), String::new()),
            (NavNode::Recent, View::Recent, tr("Recently played"), String::new()),
        ] {
            nodes.push(node);
            items.push(NavItem {
                kind: 0,
                label: label.into(),
                detail: detail.into(),
                selected: self.view == view,
                expanded: false,
            });
        }
        for a in self.lib.artists().unwrap_or_default() {
            let expanded = self.expanded.contains(&a.name);
            nodes.push(NavNode::Artist(a.name.clone()));
            items.push(NavItem {
                kind: 1,
                label: artist_label(&a.name).into(),
                detail: a.album_count.to_string().into(),
                selected: self.view == View::Artist(a.name.clone()),
                expanded,
            });
            if expanded {
                for al in self.lib.albums(Some(&a.name)).unwrap_or_default() {
                    nodes.push(NavNode::Album(a.name.clone(), al.album.clone()));
                    items.push(NavItem {
                        kind: 2,
                        label: album_label(&al.album).into(),
                        detail: al.year.map(|y| y.to_string()).unwrap_or_default().into(),
                        selected: self.view == View::Album(a.name.clone(), al.album.clone()),
                        expanded: false,
                    });
                }
            }
        }
        self.nav_nodes = nodes;
        sync_model(&self.nav_model, items, |a, b| a.kind == b.kind && a.label == b.label);
        let (sources, lyr, settings) =
            (self.view == View::Sources, self.view == View::Lyrics, self.view == View::Settings);
        self.with_state(|s| {
            s.set_sources_selected(sources);
            s.set_lyrics_selected(lyr);
            s.set_settings_selected(settings);
        });
    }

    pub(super) fn refresh_playlists(&mut self) {
        self.playlists = self.lib.playlists().unwrap_or_default();
        let selected = match self.view {
            View::Playlist(id) => Some(id),
            _ => None,
        };
        let items: Vec<PlaylistItem> = self
            .playlists
            .iter()
            .map(|p| PlaylistItem {
                id: p.id as i32,
                name: p.name.as_str().into(),
                count: p.track_count as i32,
                selected: Some(p.id) == selected,
            })
            .collect();
        sync_model(&self.pl_model, items, |a, b| a.id == b.id);
    }

    pub(super) fn clear_search(&mut self) {
        self.query.clear();
        self.with_state(|s| s.set_search_text("".into()));
    }

    pub(super) fn search_edited(&mut self, text: SharedString) {
        self.query = text.to_string();
        self.refresh_view(true);
    }

    pub(super) fn sort_by(&mut self, key: i32) {
        if matches!(self.view, View::Playlist(_) | View::MostPlayed | View::Recent) {
            return;
        }
        self.sort = match key {
            0 => SortKey::Artist,
            1 => SortKey::Album,
            2 => SortKey::Title,
            3 => SortKey::TrackNo,
            _ => SortKey::Year,
        };
        self.refresh_view(true);
    }

    fn select_node(&mut self, node: NavNode) -> View {
        self.clear_search();
        match node {
            NavNode::All => {
                self.view = View::All;
                self.sort = SortKey::Artist;
            }
            NavNode::Favorites => {
                self.view = View::Favorites;
                self.sort = SortKey::Artist;
            }
            NavNode::MostPlayed => self.view = View::MostPlayed,
            NavNode::Recent => self.view = View::Recent,
            NavNode::Artist(a) => {
                self.expanded.insert(a.clone());
                self.view = View::Artist(a);
                self.sort = SortKey::Artist;
            }
            NavNode::Album(a, al) => {
                self.view = View::Album(a, al);
                self.sort = SortKey::TrackNo;
            }
        }
        self.refresh_all(true);
        self.view.clone()
    }

    pub(super) fn nav_clicked(&mut self, index: i32) {
        if let Some(node) = self.nav_nodes.get(index as usize).cloned() {
            self.select_node(node);
        }
    }

    /// Flèche ▸ / ▾ d'un artiste : déplie ou replie ses albums sans changer de vue.
    pub(super) fn nav_toggle(&mut self, index: i32) {
        if let Some(NavNode::Artist(a)) = self.nav_nodes.get(index as usize).cloned() {
            if !self.expanded.remove(&a) {
                self.expanded.insert(a);
            }
            self.refresh_nav();
        }
    }

    /// Double-clic dans la barre latérale : la liste de lecture devient cet élément.
    pub(super) fn nav_played(&mut self, index: i32) {
        if let Some(node) = self.nav_nodes.get(index as usize).cloned() {
            let view = self.select_node(node);
            let items = self.items_for(&view);
            self.play_items(&items, 0, &view);
        }
    }

    pub(super) fn playlist_clicked(&mut self, id: i32) {
        self.clear_search();
        self.view = View::Playlist(id as i64);
        self.refresh_all(true);
    }

    pub(super) fn playlist_played(&mut self, id: i32) {
        self.playlist_clicked(id);
        let view = self.view.clone();
        let items = self.items_for(&view);
        self.play_items(&items, 0, &view);
    }

    pub(super) fn open_sources(&mut self) {
        self.clear_search();
        self.view = View::Sources;
        self.refresh_all(true);
    }

    pub(super) fn open_artist(&mut self) {
        if let View::Album(a, _) = self.view.clone() {
            self.clear_search();
            self.view = View::Artist(a);
            self.sort = SortKey::Artist;
            self.refresh_all(true);
        }
    }

    fn album_at(&self, index: i32) -> Option<(String, String)> {
        self.grid_albums.get(index as usize).cloned()
    }

    pub(super) fn album_clicked(&mut self, index: i32) {
        if let Some((a, al)) = self.album_at(index) {
            self.select_node(NavNode::Album(a, al));
        }
    }

    pub(super) fn album_played(&mut self, index: i32) {
        if let Some((a, al)) = self.album_at(index) {
            let view = View::Album(a, al);
            let items = self.items_for(&view);
            self.play_items(&items, 0, &view);
        }
    }

    pub(super) fn album_sort_changed(&mut self, kind: i32) {
        self.album_sort = kind;
        self.refresh_view(false);
    }
}
