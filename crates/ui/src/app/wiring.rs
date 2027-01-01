//! Branchement des callbacks Slint sur les méthodes de [`App`].

use std::cell::RefCell;
use std::rc::Rc;

use slint::ComponentHandle;

use super::App;
use crate::{AppState, AppWindow, LyricsState};

/// `hook!(cible, app, setter, [arguments] => méthode)` : le callback appelle la méthode.
macro_rules! hook {
    ($target:expr, $app:expr, $setter:ident, [$($arg:ident),*] => $method:ident) => {{
        let app = $app.clone();
        $target.$setter(move |$($arg),*| app.borrow_mut().$method($($arg),*));
    }};
}

/// Actions de la fenêtre principale.
pub(super) fn wire_window(win: &AppWindow, app: &Rc<RefCell<App>>) {
    let s = win.global::<AppState>();

    // Navigation
    hook!(s, app, on_search_edited, [t] => search_edited);
    hook!(s, app, on_sort_by, [k] => sort_by);
    hook!(s, app, on_nav_clicked, [i] => nav_clicked);
    hook!(s, app, on_nav_toggle, [i] => nav_toggle);
    hook!(s, app, on_nav_played, [i] => nav_played);
    hook!(s, app, on_playlist_clicked, [id] => playlist_clicked);
    hook!(s, app, on_playlist_played, [id] => playlist_played);
    hook!(s, app, on_open_sources, [] => open_sources);
    hook!(s, app, on_open_settings, [] => open_settings);
    hook!(s, app, on_open_lyrics, [] => open_lyrics);
    hook!(s, app, on_open_artist, [] => open_artist);
    hook!(s, app, on_album_clicked, [i] => album_clicked);
    hook!(s, app, on_album_played, [i] => album_played);
    hook!(s, app, on_album_sort_changed, [k] => album_sort_changed);

    // Lecture
    hook!(s, app, on_play_row, [i] => play_row);
    hook!(s, app, on_play_all, [] => play_all);
    hook!(s, app, on_play_all_shuffled, [] => play_all_shuffled);
    hook!(s, app, on_toggle_play, [] => toggle_play);
    hook!(s, app, on_next, [] => next);
    hook!(s, app, on_previous, [] => previous);
    hook!(s, app, on_toggle_shuffle, [] => toggle_shuffle);
    hook!(s, app, on_cycle_repeat, [] => cycle_repeat);
    hook!(s, app, on_seek, [f] => seek);
    hook!(s, app, on_seek_relative, [ms] => lyr_seek_relative);
    hook!(s, app, on_open_mini, [] => open_mini);
    s.on_quit(|| {
        // La boucle s'arrête : `run` enregistre alors la session.
        let _ = slint::quit_event_loop();
    });
    hook!(s, app, on_volume_changed, [v] => volume_changed);
    hook!(s, app, on_volume_released, [v] => volume_released);
    hook!(s, app, on_volume_wheel, [d] => volume_wheel);
    hook!(s, app, on_toggle_mute, [] => toggle_mute);
    hook!(s, app, on_queue_move, [from, to] => queue_move);
    hook!(s, app, on_queue_play, [src] => queue_play);

    // Playlists
    hook!(s, app, on_add_row, [i] => add_row);
    hook!(s, app, on_remove_row, [i] => remove_row);
    hook!(s, app, on_reorder_row, [from, to] => reorder_row);
    hook!(s, app, on_select_row, [i, mode] => select_row);
    hook!(s, app, on_select_all, [] => select_all);
    hook!(s, app, on_queue_selected, [i] => queue_selected);
    hook!(s, app, on_playlist_selected, [i] => playlist_selected);
    hook!(s, app, on_remove_selected, [i] => remove_selected);
    hook!(s, app, on_toggle_favorite, [i] => toggle_favorite);
    hook!(s, app, on_favorite_selected, [i, on] => favorite_selected);
    hook!(s, app, on_new_playlist, [] => new_playlist);
    hook!(s, app, on_rename_playlist, [] => rename_playlist);
    hook!(s, app, on_delete_playlist, [] => delete_playlist);
    hook!(s, app, on_choose_playlist, [id] => choose_playlist);
    hook!(s, app, on_choose_new_playlist, [] => choose_new_playlist);

    // Dossiers sources, dialogues, paramètres
    hook!(s, app, on_add_source, [] => add_source);
    hook!(s, app, on_rescan_all, [] => rescan_all);
    hook!(s, app, on_rescan_source, [i] => rescan_source);
    hook!(s, app, on_remove_source, [i] => remove_source);
    hook!(s, app, on_browse_folder, [] => browse_folder);
    hook!(s, app, on_dialog_accepted, [t] => dialog_accepted);
    hook!(s, app, on_dialog_cancelled, [] => dialog_cancelled);
    hook!(s, app, on_language_selected, [s] => language_selected);
    hook!(s, app, on_replay_gain_selected, [s] => replay_gain_selected);
    hook!(s, app, on_analyze_replay_gain, [] => analyze_replay_gain);
    hook!(s, app, on_toggle_right_panel, [] => toggle_right_panel);
}

/// Actions des paroles d'une fenêtre (principale ou détachée).
pub(super) fn wire_lyrics(s: &LyricsState<'_>, app: &Rc<RefCell<App>>) {
    hook!(s, app, on_line_clicked, [i] => lyr_line_clicked);
    hook!(s, app, on_step_line, [d] => lyr_step_line);
    hook!(s, app, on_insert_tag, [tag] => lyr_insert_tag);
    hook!(s, app, on_edit, [] => lyr_edit);
    hook!(s, app, on_edit_cancel, [] => lyr_edit_cancel);
    hook!(s, app, on_to_sync, [t] => lyr_to_sync);
    hook!(s, app, on_to_text, [] => lyr_to_text);
    hook!(s, app, on_tap_offset_changed, [ms] => lyr_set_tap_offset);
    hook!(s, app, on_tap_down, [] => lyr_tap_down);
    hook!(s, app, on_tap_up, [] => lyr_tap_up);
    hook!(s, app, on_seek_relative, [ms] => lyr_seek_relative);
    hook!(s, app, on_clear_marks, [] => lyr_clear_marks);
    hook!(s, app, on_replay_line, [i] => lyr_replay_line);
    hook!(s, app, on_save, [] => lyr_save);
    hook!(s, app, on_save_plain, [t] => lyr_save_plain);
    hook!(s, app, on_save_plain_confirmed, [t] => lyr_write_plain);
    hook!(s, app, on_save_synced, [t] => lyr_save_synced);
    hook!(s, app, on_online_open, [] => lyr_online_open);
    hook!(s, app, on_online_search, [t, a] => lyr_online_search);
    hook!(s, app, on_online_pick, [i] => lyr_online_pick);
    hook!(s, app, on_online_apply, [] => lyr_online_apply);
    hook!(s, app, on_publish_open, [] => lyr_publish_open);
    hook!(s, app, on_publish_send, [] => lyr_publish_send);
    hook!(s, app, on_detach, [] => lyr_detach);
    hook!(s, app, on_attach, [] => lyr_attach);
    hook!(s, app, on_toggle_fullscreen, [] => lyr_toggle_fullscreen);
    hook!(s, app, on_toggle_play, [] => toggle_play);
    hook!(s, app, on_next, [] => next);
    hook!(s, app, on_previous, [] => previous);
    hook!(s, app, on_seek, [f] => seek);
}
