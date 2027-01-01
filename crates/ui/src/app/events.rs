//! Événements émis par le moteur audio.

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use singalong_core::i18n::trf;
use singalong_core::player::Event;
use singalong_core::player::PlaybackState;
use singalong_core::tags;
use singalong_core::tags::TrackDetails;
use slint::Model;

use super::cover_worker::CoverJob;
use super::cover_worker::CoverKind;
use super::format::fmt_secs;
use super::rows::details_rows;
use super::with_app;
use super::App;
use crate::mpris;

impl App {
    pub(super) fn on_event(&mut self, ev: Event) {
        match ev {
            Event::StateChanged(s) => {
                self.state = s;
                self.with_state(|st| st.set_playing(s == PlaybackState::Playing));
                self.lyr_set_playing(s == PlaybackState::Playing);
                self.mpris_send(mpris::Update::Status(match s {
                    PlaybackState::Playing => mpris::Status::Playing,
                    PlaybackState::Paused => mpris::Status::Paused,
                    PlaybackState::Stopped => mpris::Status::Stopped,
                }));
                if s == PlaybackState::Paused {
                    self.save_position();
                }
            }
            Event::QueueOrder { order, current_pos } => {
                self.queue_cur = current_pos;
                if self.queue_order != order {
                    self.queue_order = order;
                    self.save_queue();
                }
                self.refresh_queue_panel();
            }
            Event::Released => self.lyr_on_released(),
            Event::TrackStarted { index } => {
                let Some(item) = self.queue.get(index).cloned() else { return };
                self.playing_path = Some(item.path.clone());
                self.current_index = Some(index);
                self.last_pos_sec = u64::MAX;
                let title = item.title();
                let (artist, album, dur_ms) = match &item.track {
                    Some(t) => (t.artist_label(), t.album_label(), t.duration_ms),
                    None => (String::new(), String::new(), 0),
                };
                self.duration = dur_ms as f32 / 1000.0;
                self.play_counter.start(Duration::from_millis(dur_ms));
                let duration = self.duration;
                self.with_state(|s| {
                    s.set_has_track(true);
                    s.set_np_title(title.as_str().into());
                    s.set_np_artist(artist.as_str().into());
                    s.set_np_album(album.as_str().into());
                    s.set_position(0.0);
                    s.set_position_text("0:00".into());
                    s.set_duration(duration);
                    s.set_duration_text(fmt_secs(dur_ms / 1000).into());
                });
                self.refresh_playing_flags();
                self.lyr_track_started(item.path.clone(), &title, &artist, &album, dur_ms);
                self.np_id += 1;
                let meta = mpris::TrackMeta {
                    id: self.np_id,
                    title: title.clone(),
                    artist: artist.clone(),
                    album: album.clone(),
                    length_us: dur_ms as i64 * 1000,
                    art_url: None,
                };
                self.np_meta = Some(meta.clone());
                self.mpris_send(mpris::Update::Track(meta));
                self.mpris_send(mpris::Update::Position(0));
                let rem = format!("-{}", fmt_secs(dur_ms / 1000));
                self.with_state(|s| s.set_remaining_text(rem.as_str().into()));
                self.request_now_playing_cover();
                let path = item.path;
                thread::spawn(move || {
                    let details = tags::read_details(&path).ok();
                    with_app(move |app| app.apply_details(path, details));
                });
            }
            Event::Position(d) => {
                if self.state == PlaybackState::Playing && self.play_counter.advance(d) {
                    self.count_play();
                }
                let new_sec = d.as_secs() != self.last_pos_sec;
                self.last_pos_sec = d.as_secs();
                self.with_state(|s| {
                    s.set_position(d.as_secs_f32());
                    if new_sec {
                        s.set_position_text(fmt_secs(d.as_secs()).into());
                    }
                });
                if new_sec {
                    let rem = format!("-{}", fmt_secs((self.duration as u64).saturating_sub(d.as_secs())));
                    self.with_state(|s| s.set_remaining_text(rem.as_str().into()));
                    self.mpris_send(mpris::Update::Position(d.as_micros() as i64));
                }
                self.lyr_position(d);
                if new_sec {
                    self.save_position();
                }
            }
            Event::QueueEnded => {
                self.lyr_position(Duration::ZERO);
                self.save_position();
                self.with_state(|s| {
                    s.set_playing(false);
                    s.set_position(0.0);
                    s.set_position_text("0:00".into());
                });
            }
            Event::Error { path, message } => {
                let name = path
                    .as_deref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.status(trf("Skipped track {name}: {message}", &[("name", &name), ("message", &message)]));
            }
        }
    }

    pub(super) fn apply_details(&mut self, path: PathBuf, details: Option<TrackDetails>) {
        if self.playing_path.as_deref() != Some(path.as_path()) {
            return;
        }
        let rows = details.as_ref().map(|d| details_rows(d, &path)).unwrap_or_default();
        self.details_model.set_vec(rows);
        self.np_details = details.map(|d| (path, d));
    }

    /// Demande la pochette de la piste en cours, s'il y en a une.
    pub(super) fn request_now_playing_cover(&self) {
        if let Some(path) = &self.playing_path {
            self.covers.request(CoverJob { kind: CoverKind::NowPlaying, tracks: vec![path.clone()] });
        }
    }

    fn refresh_playing_flags(&self) {
        for (i, item) in self.shown.iter().enumerate() {
            let now = self.playing_path.as_deref() == Some(item.path.as_path());
            if let Some(mut row) = self.rows_model.row_data(i) {
                if row.playing != now {
                    row.playing = now;
                    self.rows_model.set_row_data(i, row);
                }
            }
        }
    }
}
