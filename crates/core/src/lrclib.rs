//! Recherche et publication de paroles sur LRCLIB (<https://lrclib.net>). Rien n'est envoyé sans
//! une demande explicite de l'utilisateur : la recherche n'envoie que le titre et l'artiste,
//! la publication ce qui a été montré puis confirmé.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::library::fold;

pub const BASE_URL: &str = "https://lrclib.net";
const USER_AGENT: &str = concat!("SingAlong/", env!("CARGO_PKG_VERSION"));
const MAX_RESULTS: usize = 20;

/// Une proposition de paroles.
#[derive(Debug, Clone, PartialEq)]
pub struct OnlineLyrics {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 0 si inconnue.
    pub duration_s: u64,
    /// LRC si `synced`, sinon texte simple.
    pub text: String,
    pub synced: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    track_name: Option<String>,
    artist_name: Option<String>,
    album_name: Option<String>,
    duration: Option<f64>,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

/// Les propositions avec paroles, la durée la plus proche de celle de la piste d'abord
/// (à 2 s près, les paroles synchronisées passent devant).
fn parse(json: &str, duration_ms: u64) -> Result<Vec<OnlineLyrics>, serde_json::Error> {
    let filled = |s: Option<String>| s.filter(|t| !t.trim().is_empty());
    let mut found: Vec<OnlineLyrics> = serde_json::from_str::<Vec<Record>>(json)?
        .into_iter()
        .filter_map(|r| {
            let (text, synced) = match (filled(r.synced_lyrics), filled(r.plain_lyrics)) {
                (Some(t), _) => (t, true),
                (None, Some(t)) => (t, false),
                (None, None) => return None, // instrumental
            };
            Some(OnlineLyrics {
                title: r.track_name.unwrap_or_default(),
                artist: r.artist_name.unwrap_or_default(),
                album: r.album_name.unwrap_or_default(),
                duration_s: r.duration.unwrap_or(0.0).max(0.0).round() as u64,
                text,
                synced,
            })
        })
        .collect();
    let wanted = duration_ms / 1000;
    found.sort_by_key(|l| {
        let gap = l.duration_s.abs_diff(wanted);
        (gap > 2, !l.synced, gap)
    });
    found.truncate(MAX_RESULTS);
    Ok(found)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).build().into()
}

/// Bloquant : à appeler hors du thread de l'interface.
pub fn search(base: &str, title: &str, artist: &str, duration_ms: u64) -> Result<Vec<OnlineLyrics>, String> {
    let agent = agent();
    let mut request =
        agent.get(format!("{base}/api/search")).header("User-Agent", USER_AGENT).query("track_name", title);
    if !artist.is_empty() {
        request = request.query("artist_name", artist);
    }
    let body = request.call().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| e.to_string())?;
    parse(&body, duration_ms).map_err(|e| e.to_string())
}

/// Ce qui est publié.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Submission {
    pub track_name: String,
    pub artist_name: String,
    pub album_name: String,
    /// En secondes.
    pub duration: u64,
    pub plain_lyrics: String,
    /// LRC, vide si les paroles ne sont pas synchronisées.
    pub synced_lyrics: String,
}

/// LRCLIB a-t-il déjà des paroles pour ce morceau (même titre, même artiste, durée à 2 s près) ?
pub fn already_published(base: &str, s: &Submission) -> Result<bool, String> {
    let same = |a: &str, b: &str| fold(a.trim()) == fold(b.trim());
    let found = search(base, &s.track_name, &s.artist_name, s.duration * 1000)?;
    Ok(found.iter().any(|l| {
        l.duration_s.abs_diff(s.duration) <= 2 && same(&l.title, &s.track_name) && same(&l.artist, &s.artist_name)
    }))
}

#[derive(Deserialize)]
struct Challenge {
    prefix: String,
    target: String,
}

fn parse_target(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut target = [0u8; 32];
    for (i, byte) in target.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(target)
}

/// Preuve de travail : un entier tel que SHA-256(préfixe + entier) ≤ cible, cherché sur tous les
/// cœurs. `None` si `cancel` passe à vrai ou si rien n'est trouvé avant `limit`.
fn solve(prefix: &str, target: &[u8; 32], cancel: &AtomicBool, limit: Duration) -> Option<u64> {
    let start = Instant::now();
    let base = Sha256::new_with_prefix(prefix.as_bytes());
    let threads = thread::available_parallelism().map_or(1, |n| n.get()) as u64;
    let found = OnceLock::new();
    thread::scope(|scope| {
        for first in 0..threads {
            let (base, found) = (&base, &found);
            scope.spawn(move || {
                for (tries, nonce) in (first..).step_by(threads as usize).enumerate() {
                    if tries % 1024 == 0
                        && (found.get().is_some() || cancel.load(Ordering::Relaxed) || start.elapsed() > limit)
                    {
                        break;
                    }
                    let hash: [u8; 32] = base.clone().chain_update(nonce.to_string().as_bytes()).finalize().into();
                    if hash <= *target {
                        let _ = found.set(nonce);
                        break;
                    }
                }
            });
        }
    });
    found.get().copied()
}

/// Demande un défi, le résout puis envoie. Bloquant (quelques secondes). `Ok(false)` : annulé
/// avant l'envoi.
pub fn publish(base: &str, submission: &Submission, cancel: &AtomicBool) -> Result<bool, String> {
    let agent = agent();
    let challenge: Challenge = agent
        .post(format!("{base}/api/request-challenge"))
        .header("User-Agent", USER_AGENT)
        .send_empty()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| e.to_string())
        .and_then(|body| serde_json::from_str(&body).map_err(|e| e.to_string()))?;
    let target = parse_target(&challenge.target).ok_or("invalid challenge")?;
    // le défi expire au bout de 5 minutes
    let nonce = solve(&challenge.prefix, &target, cancel, Duration::from_secs(270));
    if cancel.load(Ordering::Relaxed) {
        return Ok(false);
    }
    let nonce = nonce.ok_or("challenge not solved in time")?;
    let body = serde_json::to_string(submission).map_err(|e| e.to_string())?;
    agent
        .post(format!("{base}/api/publish"))
        .header("User-Agent", USER_AGENT)
        .header("X-Publish-Token", format!("{}:{nonce}", challenge.prefix))
        .content_type("application/json")
        .send(body)
        .map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    const JSON: &str = r#"[
        {"trackName":"A","artistName":"X","duration":300,"syncedLyrics":"[00:01.00]loin"},
        {"trackName":"B","artistName":"X","duration":201,"plainLyrics":"simple"},
        {"trackName":"C","artistName":"X","duration":199.4,"plainLyrics":"p","syncedLyrics":"[00:01.00]s"},
        {"trackName":"D","artistName":"X","duration":200,"instrumental":true,"plainLyrics":null}
    ]"#;

    #[test]
    fn results_are_filtered_and_the_closest_synced_one_comes_first() {
        let found = parse(JSON, 200_000).unwrap();
        assert_eq!(found.iter().map(|l| l.title.as_str()).collect::<Vec<_>>(), ["C", "B", "A"]);
        assert!(found[0].synced && !found[1].synced);
    }

    #[test]
    fn the_request_carries_only_title_and_artist() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap);
            let head: Vec<String> = lines.by_ref().take_while(|l| !l.is_empty()).collect();
            let reply = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{JSON}", JSON.len());
            stream.write_all(reply.as_bytes()).unwrap();
            head
        });
        assert_eq!(search(&base, "Mon titre", "X & Y", 200_000).unwrap().len(), 3);
        let head = server.join().unwrap();
        assert!(head[0].starts_with("GET /api/search?track_name=Mon%20titre&artist_name=X%20%26%20Y "), "{}", head[0]);
        assert!(head.iter().any(|h| h.to_lowercase().starts_with("user-agent: singalong/")));
    }

    fn submission() -> Submission {
        Submission {
            track_name: "Été".into(),
            artist_name: "X".into(),
            album_name: "A".into(),
            duration: 200,
            plain_lyrics: "la".into(),
            synced_lyrics: "[00:01.00]la".into(),
        }
    }

    /// Sert les réponses dans l'ordre et rend les requêtes reçues (en-têtes puis corps).
    fn serve(replies: Vec<(&'static str, String)>) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            replies
                .into_iter()
                .map(|(status, body)| {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let (mut head, mut length) = (String::new(), 0);
                    loop {
                        let mut line = String::new();
                        reader.read_line(&mut line).unwrap();
                        if line == "\r\n" {
                            break;
                        }
                        if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
                            length = v.trim().parse().unwrap();
                        }
                        head += &line;
                    }
                    let mut sent = vec![0; length];
                    std::io::Read::read_exact(&mut reader, &mut sent).unwrap();
                    let reply = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(reply.as_bytes()).unwrap();
                    head + &String::from_utf8(sent).unwrap()
                })
                .collect()
        });
        (base, server)
    }

    #[test]
    fn publishing_solves_the_challenge_and_sends_the_token() {
        let target = format!("00FF{}", "0".repeat(60));
        let challenge = format!(r#"{{"prefix":"abc","target":"{target}"}}"#);
        let (base, server) = serve(vec![("200 OK", challenge), ("201 Created", String::new())]);
        assert_eq!(publish(&base, &submission(), &AtomicBool::new(false)), Ok(true));
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("POST /api/request-challenge "));
        assert!(requests[1].contains(r#""trackName":"Été""#) && requests[1].contains(r#""syncedLyrics""#));
        let token =
            requests[1].lines().find_map(|l| l.to_lowercase().strip_prefix("x-publish-token: abc:").map(str::to_owned));
        let hash: [u8; 32] = Sha256::digest(format!("abc{}", token.unwrap())).into();
        assert!(hash <= parse_target(&target).unwrap());
    }

    #[test]
    fn a_rejected_token_is_an_error_and_cancel_sends_nothing() {
        let challenge = format!(r#"{{"prefix":"abc","target":"{}"}}"#, "F".repeat(64));
        let (base, server) = serve(vec![("200 OK", challenge.clone()), ("400 Bad Request", "{}".into())]);
        assert!(publish(&base, &submission(), &AtomicBool::new(false)).is_err());
        server.join().unwrap();
        let (base, server) = serve(vec![("200 OK", challenge)]);
        assert_eq!(publish(&base, &submission(), &AtomicBool::new(true)), Ok(false));
        server.join().unwrap();
    }

    #[test]
    fn an_existing_entry_is_detected_despite_case_and_accents() {
        let found = r#"[{"trackName":"ete","artistName":"x","duration":201,"plainLyrics":"p"}]"#;
        let other = r#"[{"trackName":"Été","artistName":"X","duration":260,"plainLyrics":"p"}]"#;
        let (base, server) = serve(vec![("200 OK", found.into()), ("200 OK", other.into())]);
        assert_eq!(already_published(&base, &submission()), Ok(true));
        assert_eq!(already_published(&base, &submission()), Ok(false));
        server.join().unwrap();
    }

    /// Mesure manuelle à la difficulté réelle : `cargo test --release -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn solving_time_at_real_difficulty() {
        let target = parse_target(&format!("000000FF{}", "0".repeat(56))).unwrap();
        let start = Instant::now();
        for i in 0..5 {
            assert!(solve(&format!("p{i}"), &target, &AtomicBool::new(false), Duration::from_secs(300)).is_some());
        }
        println!("moyenne : {:?}", start.elapsed() / 5);
    }
}
