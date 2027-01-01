//! Journal persistant JSONL, append-only, avec rotation par taille.
//!
//! Fichiers : `journal.jsonl` (courant), puis `journal.1.jsonl` … `journal.N.jsonl`
//! (le plus ancien est supprimé). Permissions restreintes sous Unix.
//! Aucun secret n'est journalisé : seuls les réglages et résultats sont écrits.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const JOURNAL_FILE: &str = "journal.jsonl";
pub const DEFAULT_MAX_BYTES: u64 = 5 * 1024 * 1024;
pub const DEFAULT_MAX_FILES: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Event {
    /// RFC 3339, UTC.
    pub timestamp: String,
    /// info | warn | error
    pub level: String,
    /// scan | apply | rollback
    pub event: String,
    pub platform: String,
    pub action_id: Option<String>,
    pub key: Option<String>,
    pub before: Option<String>,
    pub after: Option<String>,
    /// applied | skipped | failed | rolled_back | ok | error
    pub result: String,
    pub duration_ms: u64,
    pub error: Option<String>,
}

fn archive_name(index: usize) -> String {
    format!("journal.{index}.jsonl")
}

/// Date/heure UTC au format RFC 3339 (secondes), sans dépendance externe.
pub fn rfc3339_utc(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Algorithme de Howard Hinnant : jours depuis 1970-01-01 → (année, mois, jour).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn ensure_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|error| format!("dossier du journal : {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("permissions du journal : {error}"))?;
    }
    Ok(())
}

fn open_append(path: &Path) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .map_err(|error| format!("ouverture du journal : {error}"))
}

/// Décale les archives puis déplace le fichier courant en `journal.1.jsonl`.
fn rotate(dir: &Path, max_files: usize) -> Result<(), String> {
    let current = dir.join(JOURNAL_FILE);
    if max_files <= 1 {
        return remove_if_exists(&current);
    }
    remove_if_exists(&dir.join(archive_name(max_files - 1)))?;
    for index in (1..max_files - 1).rev() {
        let from = dir.join(archive_name(index));
        if from.exists() {
            fs::rename(&from, dir.join(archive_name(index + 1)))
                .map_err(|error| format!("rotation du journal : {error}"))?;
        }
    }
    if current.exists() {
        fs::rename(&current, dir.join(archive_name(1)))
            .map_err(|error| format!("rotation du journal : {error}"))?;
    }
    Ok(())
}

fn remove_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("rotation du journal : {error}")),
    }
}

/// Ajoute un événement avec les limites par défaut (5 Mo, 10 fichiers).
pub fn append(dir: &Path, event: &Event) -> Result<(), String> {
    append_with_limits(dir, event, DEFAULT_MAX_BYTES, DEFAULT_MAX_FILES)
}

pub fn append_with_limits(
    dir: &Path,
    event: &Event,
    max_bytes: u64,
    max_files: usize,
) -> Result<(), String> {
    ensure_dir(dir)?;
    let path = dir.join(JOURNAL_FILE);
    let size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    if size >= max_bytes {
        rotate(dir, max_files)?;
    }
    let mut line = serde_json::to_string(event).map_err(|error| error.to_string())?;
    line.push('\n');
    let mut file = open_append(&path)?;
    file.write_all(line.as_bytes())
        .map_err(|error| format!("écriture du journal : {error}"))
}

/// Lit les événements du plus récent au plus ancien, jusqu'à `limit`.
/// Les lignes illisibles sont ignorées ; une erreur d'E/S autre que « absent » est remontée.
pub fn read_events(dir: &Path, limit: usize) -> Result<Vec<Event>, String> {
    let mut events = Vec::new();
    let names = std::iter::once(JOURNAL_FILE.to_string())
        .chain((1..DEFAULT_MAX_FILES).map(archive_name));
    for name in names {
        let file = match File::open(dir.join(&name)) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("lecture du journal : {error}")),
        };
        let lines: Vec<String> = BufReader::new(file).lines().map_while(Result::ok).collect();
        for line in lines.iter().rev() {
            if let Ok(event) = serde_json::from_str::<Event>(line) {
                events.push(event);
                if events.len() >= limit {
                    return Ok(events);
                }
            }
        }
    }
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bo-journal-{}-{}",
            std::process::id(),
            name
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn sample(index: usize) -> Event {
        Event {
            timestamp: rfc3339_utc(UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
            level: "info".to_string(),
            event: "apply".to_string(),
            platform: "windows".to_string(),
            action_id: Some(format!("action-{index}")),
            key: Some("screen_off_seconds".to_string()),
            before: Some("0".to_string()),
            after: Some("300".to_string()),
            result: "applied".to_string(),
            duration_ms: 12,
            error: Some("guillemets \" et retour\nligne".to_string()),
        }
    }

    #[test]
    fn rfc3339_matches_known_instants() {
        assert_eq!(rfc3339_utc(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(
            rfc3339_utc(UNIX_EPOCH + Duration::from_secs(951_782_400)),
            "2000-02-29T00:00:00Z"
        );
        assert_eq!(
            rfc3339_utc(UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
            "2023-11-14T22:13:20Z"
        );
    }

    #[test]
    fn round_trip_preserves_escaped_fields() {
        let dir = temp_dir("roundtrip");
        append(&dir, &sample(1)).expect("append");
        let events = read_events(&dir, 10).expect("read");
        assert_eq!(events, vec![sample(1)]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_returns_newest_first_and_respects_limit() {
        let dir = temp_dir("order");
        for index in 0..5 {
            append(&dir, &sample(index)).expect("append");
        }
        let events = read_events(&dir, 2).expect("read");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].action_id.as_deref(), Some("action-4"));
        assert_eq!(events[1].action_id.as_deref(), Some("action-3"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotation_keeps_at_most_max_files() {
        let dir = temp_dir("rotation");
        for index in 0..30 {
            append_with_limits(&dir, &sample(index), 300, 3).expect("append");
        }
        let files: Vec<_> = fs::read_dir(&dir).unwrap().filter_map(Result::ok).collect();
        assert!(files.len() <= 3, "found {} files", files.len());
        assert!(dir.join(JOURNAL_FILE).exists());
        let events = read_events(&dir, 1000).expect("read");
        assert!(!events.is_empty());
        assert_eq!(events[0].action_id.as_deref(), Some("action-29"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupted_lines_are_skipped() {
        let dir = temp_dir("corrupt");
        append(&dir, &sample(1)).expect("append");
        let mut file = OpenOptions::new()
            .append(true)
            .open(dir.join(JOURNAL_FILE))
            .unwrap();
        file.write_all(b"{pas du json\n").unwrap();
        append(&dir, &sample(2)).expect("append");
        let events = read_events(&dir, 10).expect("read");
        assert_eq!(events.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn files_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("perms");
        append(&dir, &sample(1)).expect("append");
        let file_mode = fs::metadata(dir.join(JOURNAL_FILE)).unwrap().permissions().mode();
        let dir_mode = fs::metadata(&dir).unwrap().permissions().mode();
        assert_eq!(file_mode & 0o777, 0o600);
        assert_eq!(dir_mode & 0o777, 0o700);
        let _ = fs::remove_dir_all(&dir);
    }
}
