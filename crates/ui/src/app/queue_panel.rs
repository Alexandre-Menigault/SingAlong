//! File de lecture (panneau de droite).

use singalong_core::i18n::tr;
use singalong_core::i18n::trf;
use singalong_core::player::Command;

use super::format::fmt_secs;
use super::format::plural;
use super::App;
use crate::QueueRow;

impl App {
    /// Reconstruit la liste du panneau : en cours / à suivre / ensuite.
    pub(super) fn refresh_queue_panel(&mut self) {
        let mut rows: Vec<QueueRow> = Vec::new();
        let mut first_up = 0;
        {
            let order = &self.queue_order;
            let header = |t: &str| QueueRow {
                kind: 0,
                title: t.into(),
                artist: "".into(),
                duration: "".into(),
                up_index: -1,
                src: -1,
            };
            let row = |kind: i32, src: usize, up: i32| {
                let (title, artist, dur) = match self.queue.get(src) {
                    Some(item) => match &item.track {
                        Some(t) => (item.title(), t.artist_label(), fmt_secs(t.duration_ms / 1000)),
                        None => (item.title(), String::new(), String::new()),
                    },
                    None => Default::default(),
                };
                QueueRow {
                    kind,
                    title: title.as_str().into(),
                    artist: artist.as_str().into(),
                    duration: dur.as_str().into(),
                    up_index: up,
                    src: src as i32,
                }
            };
            if let Some(&cur_src) = order.get(self.queue_cur) {
                rows.push(header(&tr("NOW")));
                rows.push(row(1, cur_src, -1));
                let upcoming = &order[(self.queue_cur + 1).min(order.len())..];
                if !upcoming.is_empty() {
                    rows.push(header(&tr("UP NEXT")));
                    first_up = rows.len() as i32;
                    rows.push(row(2, upcoming[0], 0));
                    if upcoming.len() > 1 {
                        rows.push(header(
                            &trf("LATER · {n}", &[("n", &plural(upcoming.len() - 1, "track", "tracks"))])
                                .to_uppercase(),
                        ));
                        for (i, &src) in upcoming.iter().enumerate().skip(1) {
                            rows.push(row(3, src, i as i32));
                        }
                    }
                }
            }
        }
        self.queue_model.set_vec(rows);
        self.with_state(|s| s.set_queue_first_up(first_up));
    }

    /// Glisser-déposer dans la file : indices relatifs à la liste « à venir » (0 = prochaine).
    pub(super) fn queue_move(&mut self, from: i32, to: i32) {
        if from >= 0 && to >= 0 && from != to {
            self.send(Command::MoveUpcoming { from: from as usize, to: to as usize });
        }
    }

    pub(super) fn queue_play(&mut self, src: i32) {
        if src >= 0 {
            self.send(Command::PlayIndex(src as usize));
        }
    }
}
