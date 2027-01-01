# SingAlong : contexte du projet

État au 1er janvier 2027. Le `README.md` (en anglais) décrit les fonctions, les raccourcis et l'installation.

## Objectif

Application de bureau de lecture audio en Rust pour Linux (développement sous CachyOS, KDE Plasma) :
bibliothèque locale, playlists, file d'attente et paroles (lecture, saisie, synchronisation, recherche,
publication).

## Décisions prises

| Sujet | Décision |
|---|---|
| Interface | Slint ~1.18, un fichier par widget, panneau ou vue ; Skia sur Vulkan, repli logiciel |
| Audio | rodio 0.21 / Symphonia, moteur dans son propre thread, piloté par `Command` / `Event` |
| Données | SQLite (rusqlite) pour la bibliothèque, JSON pour les préférences et la session |
| Tags et paroles | lofty ; paroles en LRC dans le champ standard du fichier |
| Traduction | chaînes sources en anglais, catalogue français `.po` |
| Bureau | MPRIS, instance unique, icône, AppImage et binaire via GitHub Actions |
| Apparence | accent violet `#6a32d1`, remplacé par une couleur de la pochette quand elle en fournit une |
| ReplayGain | lu dans les tags, désactivé par défaut, avec limitation des crêtes |
| LRCLIB | recherche et publication à la demande de l'utilisateur |
| Qualité | `unsafe_code` interdit, Clippy sans avertissement, Rust ≥ 1.92 |

**Reporté ou écarté**
- Édition des tags : reportée, ne pas la faire pour l'instant.
- Égaliseur : mis de côté pour plus tard.
- Abandonnés : M3U, playlists intelligentes, minuterie de mise en veille.

## État actuel

Les 5 lots du plan sont terminés, ainsi que la publication des paroles.

1. Multi-sélection et ajout à la file d'attente
2. Favoris, statistiques d'écoute, surveillance des dossiers
3. ReplayGain
4. Recherche de paroles en ligne et recherche dans les paroles
5. Couleur tirée de la pochette et mini-lecteur

Dernières vérifications : `fmt` et `clippy` propres ; 47 tests réussis (37 cœur, 1 traduction, 9 interface)
et 1 ignoré volontairement (mesure de la durée de la preuve de travail).

**Limites des vérifications**
- LRCLIB n'était pas joignable depuis l'environnement de développement : recherche et publication ont été
  testées avec un faux serveur local. Un essai contre le vrai service reste à faire.
- L'affichage a été vérifié sur un écran virtuel sans gestionnaire de fenêtres. À tester sous KDE Wayland :
  masquage et retour de la fenêtre principale avec le mini-lecteur, option « toujours au premier plan »
  (sinon « Conserver au-dessus des autres » dans KWin).
- Sous KDE Plasma, relancer l'application met en valeur son entrée dans la barre des tâches sans la
  ramener au premier plan.

**Non pris en charge** : paroles `SYLT` dans les MP3, fichiers `.lrc` séparés, LRC mot à mot.

## Organisation du code

```
crates/core   logique sans interface
  player.rs       moteur audio          queue.rs      ordre, aléatoire, répétition
  library/        SQLite, scan, écoutes, index des paroles, migrations
  covers.rs       pochettes et accent   lyrics.rs     LRC
  lrclib.rs       recherche/publication replaygain.rs, watch.rs, prefs.rs, session.rs
crates/ui
  src/app/        logique de l'interface (lyrics/ : fenêtre, éditeur, en ligne, publication)
  ui/             fichiers .slint (widgets/, panels/, views/, windows/)
crates/cli    outil de test en ligne de commande
packaging/    .desktop, icônes, installation, AppImage
```

## Code important

### Commandes du moteur (`core/src/player.rs`)

`SetQueue`, `Restore`, `Enqueue`, `Play`, `Pause`, `Toggle`, `Stop`, `Next`, `Previous`, `Seek`, `Release`,
`PlayIndex`, `MoveUpcoming`, `SetVolume`, `SetShuffle`, `SetRepeat`, `SetReplayGain`, `Shutdown`.

Événements : `StateChanged`, `TrackStarted`, `Position` (~25 par seconde), `QueueEnded`, `Released`,
`QueueOrder`, `Error`.

### Base de données (`core/src/library/`)

Tables : `tracks`, `playlists`, `playlist_items`, `favorites`, `plays`, `track_lyrics`.
Schéma versionné par `PRAGMA user_version` (actuellement 2, voir `migrations.rs`). La v2 met `mtime = -1`
sur les pistes avec paroles pour les réindexer au scan suivant.

Une écoute compte à la moitié de la durée ou après 4 minutes ; les sauts dans la piste ne comptent pas.

### Couleur de la pochette

`Thumb::accent()` (`core/src/covers.rs`) prend la teinte vive dominante et la ramène à une luminance fixe.
Il renvoie `None` pour une image presque grise, et le violet est alors conservé.

```rust
pub struct Accent {
    pub base: [u8; 3], // fonds pleins, assez sombre pour du texte blanc
    pub text: [u8; 3], // texte et icônes
}
const BASE_LUMINANCE: f32 = 0.10;
const TEXT_LUMINANCE: f32 = 0.18;
```

`ui/ui/theme.slint` choisit la couleur :

```slint
out property <color> accent: self.tinted ? self.tint : #6a32d1;
```

Chaque fenêtre a sa propre instance de `Theme`. Toute nouvelle fenêtre doit être ajoutée à `apply_accent`
(`ui/src/app/accent.rs`).

Sur un fond de pochette, la barre de progression prend la couleur du texte (`mini-player.slint`) :

```slint
fill: LyricsState.over-cover ? LyricsState.ink : Theme.accent;
```

### Publication sur LRCLIB (`core/src/lrclib.rs`)

1. `already_published` : même titre et même artiste, durée à 2 s près.
2. `POST /api/request-challenge`, puis preuve de travail `SHA-256(préfixe + nonce) ≤ cible` sur tous les cœurs.
3. `POST /api/publish` avec l'en-tête `X-Publish-Token: préfixe:nonce`.

Titre, artiste et album doivent être renseignés. `sha2` est optimisé même en développement (`Cargo.toml`).

## Travailler sur le projet

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace      # avant tout essai : clippy et test ne reconstruisent pas les binaires
cargo run -p singalong-ui --release
```

- Toute chaîne affichée doit être ajoutée à `crates/core/i18n/fr/LC_MESSAGES/singalong-ui.po`, sinon le
  test `i18n_coverage` échoue.
- Reconstruire aussi la CLI après un ajout de préférence : un ancien binaire efface les nouveaux champs.
- Le dossier n'est pas un dépôt Git dans l'environnement de développement ; chaque livraison est un zip.

## Prochaines étapes

Aucun développement n'est en attente. Propositions :

1. Tester sous KDE le mini-lecteur et la couleur des pochettes.
2. Essayer la recherche et la publication sur le vrai LRCLIB (publier uniquement des paroles correctes,
   l'envoi est public).
3. Plus tard, si souhaité : égaliseur, puis édition des tags.
