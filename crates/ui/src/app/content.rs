//! Contenu de la vue centrale : pistes, grille d'albums d'un artiste, dossiers sources.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use singalong_core::i18n::{tr, trf};
use singalong_core::library::{album_label, artist_label};
use singalong_core::library::{fold, Track};
use slint::{Image, Model, SharedString};

use super::cover_worker::{CoverJob, CoverKind};
use super::format::{fmt_total, plural};
use super::playback::SMART_LIMIT;
use super::rows::{row_of, sort_index};
use super::types::{Item, View};
use super::App;
use crate::{AlbumCard, AppState, SourceDir, TrackRow};

/// Valeurs de la propriété Slint `main-view`.
const MAIN_TRACKS: i32 = 0;
const MAIN_ALBUMS: i32 = 1;
const MAIN_SOURCES: i32 = 2;
const MAIN_LYRICS: i32 = 3;
const MAIN_SETTINGS: i32 = 4;

/// En-tête d'une vue sans pochette.
struct Header {
    title: String,
    subtitle: String,
    can_play: bool,
}

/// Contenu calculé d'une vue « liste de pistes ».
#[derive(Default)]
struct TrackList {
    title: String,
    artist: String,
    subtitle_prefix: String,
    items: Vec<Item>,
    /// Pistes dont on tire la pochette d'en-tête (vue album uniquement).
    cover_tracks: Option<Vec<PathBuf>>,
}

impl App {
    pub(super) fn refresh_all(&mut self, reset: bool) {
        self.refresh_nav();
        self.refresh_playlists();
        self.refresh_view(reset);
    }

    /// Reconstruit la vue centrale selon la sélection.
    /// `reset` : revenir en haut de la liste (changement de vue / de recherche).
    pub(super) fn refresh_view(&mut self, reset: bool) {
        if reset {
            self.scroll_token += 1;
        }
        let query = self.query.trim().to_owned();
        match self.view.clone() {
            View::Lyrics => self.show_lyrics_view(),
            View::Settings => self.show_header(MAIN_SETTINGS, Header::title_only(tr("Settings"))),
            View::Sources => self.show_sources_view(),
            // Un artiste sans recherche = grille d'albums ; avec recherche = ses pistes filtrées.
            View::Artist(artist) if query.is_empty() => self.show_albums_view(&artist),
            _ => self.show_tracks_view(&query, !reset),
        }
    }

    fn show_lyrics_view(&self) {
        let token = self.scroll_token;
        self.with_state(|s| {
            s.set_main_view(MAIN_LYRICS);
            s.set_scroll_reset(token);
        });
    }

    fn show_header(&self, main_view: i32, header: Header) {
        let token = self.scroll_token;
        self.with_state(|s| {
            s.set_main_view(main_view);
            s.set_view_title(header.title.as_str().into());
            s.set_view_subtitle(header.subtitle.as_str().into());
            s.set_view_artist(SharedString::default());
            s.set_view_show_cover(false);
            s.set_view_can_play(header.can_play);
            s.set_scroll_reset(token);
        });
    }

    fn show_sources_view(&mut self) {
        let (n_dirs, n_tracks) = self.refresh_sources();
        let subtitle =
            format!("{} · {}", plural(n_dirs, "folder", "folders"), plural(n_tracks as usize, "track", "tracks"));
        self.show_header(MAIN_SOURCES, Header { title: tr("Source folders"), subtitle, can_play: false });
    }

    fn show_albums_view(&mut self, artist: &str) {
        let (n_albums, n_tracks) = self.refresh_albums(artist);
        let subtitle = format!("{} · {}", plural(n_albums, "album", "albums"), plural(n_tracks, "track", "tracks"));
        self.show_header(MAIN_ALBUMS, Header { title: artist_label(artist), subtitle, can_play: n_tracks > 0 });
    }

    /// `keep_selection` : même vue reconstruite (scan, écoute comptée…), la sélection reste.
    fn show_tracks_view(&mut self, query: &str, keep_selection: bool) {
        let kept: HashSet<PathBuf> = if keep_selection {
            let selected = self.rows_model.iter().map(|r| r.selected);
            self.shown.iter().zip(selected).filter(|(_, s)| *s).map(|(i, _)| i.path.clone()).collect()
        } else {
            HashSet::new()
        };
        let list = self.track_list(query);
        let total_ms: u64 = list.items.iter().filter_map(|i| i.track.as_ref()).map(|t| t.duration_ms).sum();
        let mut subtitle = format!("{}{}", list.subtitle_prefix, plural(list.items.len(), "track", "tracks"));
        if !list.items.is_empty() {
            subtitle = format!("{subtitle} · {}", fmt_total(total_ms));
        }
        let in_playlist = matches!(self.view, View::Playlist(_));
        let empty = empty_text(query, &self.view);
        let fixed_order = in_playlist || matches!(self.view, View::MostPlayed | View::Recent);
        let counts = (self.view == View::MostPlayed).then(|| self.lib.play_counts().unwrap_or_default());

        self.shown = list.items;
        let rows: Vec<TrackRow> = self
            .shown
            .iter()
            .map(|i| {
                let mut row = row_of(i, self.playing_path.as_deref());
                row.favorite = self.favorites.contains(&i.path);
                row.selected = kept.contains(&i.path);
                if let Some(counts) = &counts {
                    row.number = counts.get(&i.path).copied().unwrap_or(0).to_string().into();
                }
                row
            })
            .collect();
        let selected = rows.iter().filter(|r| r.selected).count() as i32;
        self.rows_model.set_vec(rows);
        self.select_anchor = None;
        self.with_state(|s| s.set_selected_count(selected));

        let can_play = self.shown.iter().any(Item::playable);
        let sort = sort_index(self.sort);
        let token = self.scroll_token;
        let show_cover = list.cover_tracks.is_some();
        self.with_state(|s: &AppState<'_>| {
            s.set_main_view(MAIN_TRACKS);
            s.set_view_title(list.title.as_str().into());
            s.set_view_subtitle(subtitle.as_str().into());
            s.set_view_artist(list.artist.as_str().into());
            s.set_view_show_cover(show_cover);
            s.set_view_can_play(can_play);
            s.set_sort_key(sort);
            s.set_in_playlist(in_playlist);
            s.set_fixed_order(fixed_order);
            s.set_play_column(counts.is_some());
            s.set_can_reorder(in_playlist && query.is_empty());
            s.set_empty_text(empty.as_str().into());
            s.set_scroll_reset(token);
        });

        if let Some(tracks) = list.cover_tracks {
            self.request_header_cover(tracks);
        }
    }

    fn track_list(&mut self, query: &str) -> TrackList {
        match self.view.clone() {
            View::Artist(artist) => TrackList {
                title: artist_label(&artist),
                items: self.library_items(query, |t| t.album_artist == artist),
                ..TrackList::default()
            },
            View::Album(artist, album) => self.album_track_list(query, artist, album),
            View::Playlist(id) => match self.playlists.iter().find(|p| p.id == id).map(|p| p.name.clone()) {
                Some(name) => TrackList { title: name, items: self.playlist_items(id, query), ..TrackList::default() },
                None => {
                    // Playlist supprimée entre-temps.
                    self.view = View::All;
                    self.all_track_list(query)
                }
            },
            View::All => self.all_track_list(query),
            View::Favorites => TrackList {
                title: tr("Favorites"),
                items: self.library_items(query, |t| self.favorites.contains(&t.path)),
                ..TrackList::default()
            },
            View::MostPlayed => {
                let tracks = self.lib.most_played(SMART_LIMIT);
                TrackList { title: tr("Most played"), items: self.history_items(tracks, query), ..TrackList::default() }
            }
            View::Recent => {
                let tracks = self.lib.recently_played(SMART_LIMIT);
                TrackList {
                    title: tr("Recently played"),
                    items: self.history_items(tracks, query),
                    ..TrackList::default()
                }
            }
            View::Sources | View::Lyrics | View::Settings => TrackList::default(),
        }
    }

    fn all_track_list(&self, query: &str) -> TrackList {
        TrackList { title: tr("All tracks"), items: self.library_items(query, |_| true), ..TrackList::default() }
    }

    fn album_track_list(&self, query: &str, artist: String, album: String) -> TrackList {
        let cover_tracks = self.album_paths(&artist, &album);
        let items = self.library_items(query, |t| t.album_artist == artist && t.album == album);
        let year = items.iter().filter_map(|i| i.track.as_ref()).filter_map(|t| t.year).min();
        TrackList {
            title: album_label(&album),
            artist: artist_label(&artist),
            subtitle_prefix: year.map(|y| format!("{y} · ")).unwrap_or_default(),
            items,
            cover_tracks: Some(cover_tracks),
        }
    }

    fn album_paths(&self, artist: &str, album: &str) -> Vec<PathBuf> {
        self.lib.tracks_of_album(artist, album).unwrap_or_default().into_iter().map(|t| t.path).collect()
    }

    /// Pistes d'une playlist dont tous les mots de `query` apparaissent, ou dont les paroles
    /// contiennent l'expression.
    fn playlist_items(&self, id: i64, query: &str) -> Vec<Item> {
        let items = self.lib.playlist_entries(id).unwrap_or_default().into_iter().map(Item::of_entry).collect();
        self.filter_items(items, query)
    }

    fn history_items(&self, tracks: singalong_core::Result<Vec<Track>>, query: &str) -> Vec<Item> {
        self.filter_items(tracks.unwrap_or_default().into_iter().map(Item::of_track).collect(), query)
    }

    fn filter_items(&self, items: Vec<Item>, query: &str) -> Vec<Item> {
        let lyrics = self.lyric_matches(query);
        let query = fold(query);
        items
            .into_iter()
            .filter_map(|mut item| {
                item.lyric = lyrics.get(&item.path).cloned();
                (item.lyric.is_some() || matches_query(&item, &query)).then_some(item)
            })
            .collect()
    }

    fn lyric_matches(&self, query: &str) -> HashMap<PathBuf, String> {
        self.lib.lyric_matches(query).unwrap_or_default()
    }

    fn library_items(&self, query: &str, keep: impl Fn(&Track) -> bool) -> Vec<Item> {
        let lyrics = self.lyric_matches(query);
        let found = if lyrics.is_empty() {
            self.lib.search(query, self.sort)
        } else {
            let by_name: HashSet<PathBuf> =
                self.lib.search(query, self.sort).unwrap_or_default().into_iter().map(|t| t.path).collect();
            self.lib.all_tracks(self.sort).map(|mut all| {
                all.retain(|t| by_name.contains(&t.path) || lyrics.contains_key(&t.path));
                all
            })
        };
        match found {
            Ok(tracks) => tracks
                .into_iter()
                .filter(|t| keep(t))
                .map(|t| {
                    let mut item = Item::of_track(t);
                    item.lyric = lyrics.get(&item.path).cloned();
                    item
                })
                .collect(),
            Err(e) => {
                self.status(trf("Error reading the library: {e}", &[("e", &e.to_string())]));
                Vec::new()
            }
        }
    }

    fn request_header_cover(&mut self, tracks: Vec<PathBuf>) {
        self.header_gen += 1;
        self.covers.latest_header.store(self.header_gen, Ordering::Relaxed);
        self.with_state(|s| s.set_view_has_cover(false));
        self.covers.request(CoverJob { kind: CoverKind::Header { gen: self.header_gen }, tracks });
    }

    /// Grille d'albums d'un artiste (année décroissante par défaut). Retourne (albums, pistes).
    fn refresh_albums(&mut self, artist: &str) -> (usize, usize) {
        let mut albums = self.lib.albums(Some(artist)).unwrap_or_default();
        match self.album_sort {
            0 => albums.sort_by_key(|a| (Reverse(a.year.map(i64::from).unwrap_or(-1)), fold(&a.album))),
            1 => albums.sort_by_key(|a| (a.year.map(i64::from).unwrap_or(i64::MAX), fold(&a.album))),
            _ => albums.sort_by_key(|a| fold(&a.album)),
        }
        self.grid_gen += 1;
        self.covers.latest_grid.store(self.grid_gen, Ordering::Relaxed);
        self.grid_albums = albums.iter().map(|a| (a.album_artist.clone(), a.album.clone())).collect();

        let cards: Vec<AlbumCard> = albums
            .iter()
            .map(|a| {
                let tracks = plural(a.track_count as usize, "track", "tracks");
                let subtitle = match a.year {
                    Some(y) => format!("{y} · {tracks}"),
                    None => tracks,
                };
                AlbumCard {
                    title: album_label(&a.album).into(),
                    subtitle: subtitle.into(),
                    cover: Image::default(),
                    has_cover: false,
                }
            })
            .collect();
        self.albums_model.set_vec(cards);
        self.with_state(|s| s.set_album_sort(self.album_sort));

        for (index, a) in albums.iter().enumerate() {
            let tracks = self.album_paths(&a.album_artist, &a.album);
            self.covers.request(CoverJob { kind: CoverKind::Grid { gen: self.grid_gen, index }, tracks });
        }
        (albums.len(), albums.iter().map(|a| a.track_count as usize).sum())
    }

    /// Liste des dossiers sources. Retourne (dossiers, pistes en cache).
    fn refresh_sources(&mut self) -> (usize, u64) {
        let dirs: Vec<SourceDir> = self
            .prefs
            .library_dirs
            .iter()
            .map(|d| {
                let missing = !d.is_dir();
                let detail = if missing {
                    tr("Folder not found")
                } else {
                    plural(self.lib.count_tracks_under(d).unwrap_or(0) as usize, "track", "tracks")
                };
                SourceDir { path: d.display().to_string().into(), detail: detail.into(), missing }
            })
            .collect();
        let n = dirs.len();
        self.sources_model.set_vec(dirs);
        (n, self.lib.track_count().unwrap_or(0))
    }
}

impl Header {
    fn title_only(title: String) -> Self {
        Header { title, subtitle: String::new(), can_play: false }
    }
}

/// Texte affiché quand la liste est vide.
fn empty_text(query: &str, view: &View) -> String {
    if !query.is_empty() {
        trf("No results for “{query}”.", &[("query", query)])
    } else if *view == View::Favorites {
        tr("No favorite yet.\nClick the heart of a track to add it.")
    } else if matches!(view, View::MostPlayed | View::Recent) {
        tr("Nothing here yet.\nA track counts once you have heard half of it.")
    } else if matches!(view, View::Playlist(_)) {
        tr("This playlist is empty.\nUse a track's + button to add it.")
    } else {
        tr("The library is empty.\nOpen “Source folders” to add your music.")
    }
}

/// `query` doit déjà être repliée (voir [`fold`]).
fn matches_query(item: &Item, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let haystack = fold(&match &item.track {
        Some(t) => format!("{} {} {} {}", t.title, t.artist_label(), t.album_artist_label(), t.album_label()),
        None => item.path.to_string_lossy().into_owned(),
    });
    query.split_whitespace().all(|word| haystack.contains(word))
}
