use super::rules::*;
use rusqlite::{params, Connection};
use std::path::Path;

#[derive(serde::Serialize)]
pub struct Entry {
    name: String,
    confirmed: bool,
    blocked: bool,
    detail: String,
    uses: u32,
}

pub fn entries(dir: &Path) -> Result<Vec<Entry>, String> {
    let path = dir.join("redvine.sqlite3");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    load_entries(&db).map_err(|e| e.to_string())
}

pub fn clear_blocked(dir: &Path) -> Result<usize, String> {
    let path = dir.join("redvine.sqlite3");
    if !path.exists() {
        return Ok(0);
    }
    let db = Connection::open(path).map_err(|e| e.to_string())?;
    let removed = db
        .execute("DELETE FROM patterns WHERE blocked = 1", [])
        .map_err(|e| e.to_string())?;
    Ok(removed)
}

pub fn reset_library(dir: &Path) -> Result<(), String> {
    let path = dir.join("redvine.sqlite3");
    if !path.exists() {
        return Ok(());
    }
    let db = Connection::open(path).map_err(|e| e.to_string())?;
    db.execute_batch(
        "DELETE FROM patterns; DELETE FROM observations; DELETE FROM unlabelled;",
    )
    .map_err(|e| e.to_string())
}

const PATTERN_VERSION: i64 = 3;
const IDENTIFY_MAX_DIST: f32 = 12.5;
const IDENTIFY_MIN_MARGIN: f32 = 4.5;
const MERGE_SAME_DIST: f32 = 12.5;
const CONFLICT_DIST: f32 = 16.5;
const BLOCKED_VETO_DIST: f32 = 17.0;

fn load_entries(db: &Connection) -> rusqlite::Result<Vec<Entry>> {
    let mut query = db.prepare(
        "SELECT name, MAX(votes>=2 AND blocked=0), MAX(blocked=1),
        COALESCE((SELECT details FROM observations WHERE item=name AND action IN ('shop','details')
            AND length(details)>0 ORDER BY rowid DESC LIMIT 1),''),
        (SELECT COUNT(*) FROM observations WHERE item=name AND action IN ('use','trigger-context'))
        FROM patterns WHERE version=? GROUP BY name ORDER BY MAX(id) DESC",
    )?;
    let rows = query.query_map([PATTERN_VERSION], |r| {
        Ok(Entry {
            name: r.get(0)?,
            confirmed: r.get(1)?,
            blocked: r.get(2)?,
            detail: r.get(3)?,
            uses: r.get(4)?,
        })
    })?;
    rows.collect()
}

struct Pattern {
    id: i64,
    kind: String,
    name: &'static str,
    feature: Vec<u8>,
    votes: usize,
    blocked: bool,
    evidence: String,
}

pub struct Library {
    db: Connection,
    patterns: Vec<Pattern>,
    pub session: i64,
}

pub fn distance(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return f32::MAX;
    }
    if a.len() >= 192 && a.len() % 3 == 0 {
        let cells = (a.len() / 3) as f32;
        let mut ml = 0.0f32;
        for (ca, cb) in a.chunks_exact(3).zip(b.chunks_exact(3)) {
            let la = (ca[0] as f32 + ca[1] as f32 + ca[2] as f32) * (1.0 / 3.0);
            let lb = (cb[0] as f32 + cb[1] as f32 + cb[2] as f32) * (1.0 / 3.0);
            ml += la - lb;
        }
        ml /= cells;
        let mut sq = 0.0f32;
        for (ca, cb) in a.chunks_exact(3).zip(b.chunks_exact(3)) {
            let (ra, ga, ba) = (ca[0] as f32, ca[1] as f32, ca[2] as f32);
            let (rb, gb, bb) = (cb[0] as f32, cb[1] as f32, cb[2] as f32);
            let dl = (ra + ga + ba - rb - gb - bb) * (1.0 / 3.0) - ml;
            let drg = (ra - ga) - (rb - gb);
            let dbg = (ba - ga) - (bb - gb);
            sq += dl * dl + 0.85 * (drg * drg + dbg * dbg);
        }
        return (sq / cells).sqrt();
    }
    let mean = a
        .iter()
        .zip(b)
        .map(|(&x, &y)| x as f32 - y as f32)
        .sum::<f32>()
        / a.len() as f32;
    (a.iter()
        .zip(b)
        .map(|(&x, &y)| (x as f32 - y as f32 - mean).powi(2))
        .sum::<f32>()
        / a.len() as f32)
        .sqrt()
}

impl Library {
    pub fn open(dir: &Path) -> rusqlite::Result<Self> {
        Self::init(Connection::open(dir.join("redvine.sqlite3"))?)
    }

    pub fn init(db: Connection) -> rusqlite::Result<Self> {
        db.execute_batch("CREATE TABLE IF NOT EXISTS sessions(id INTEGER PRIMARY KEY, started INTEGER DEFAULT(unixepoch()));
            CREATE TABLE IF NOT EXISTS patterns(id INTEGER PRIMARY KEY, kind TEXT, name TEXT, feature BLOB, votes INTEGER, blocked INTEGER DEFAULT 0, evidence TEXT, version INTEGER DEFAULT 1);
            CREATE TABLE IF NOT EXISTS observations(session INTEGER, round INTEGER, action TEXT, item TEXT, details TEXT, seen INTEGER DEFAULT(unixepoch()));
            CREATE TABLE IF NOT EXISTS unlabelled(kind TEXT, feature BLOB, session INTEGER, round INTEGER, PRIMARY KEY(kind,feature));
            CREATE INDEX IF NOT EXISTS history ON observations(item,action);
            INSERT INTO sessions DEFAULT VALUES;")?;
        let session = db.last_insert_rowid();
        let mut patterns = vec![];
        {
            let mut query = db.prepare(
                "SELECT id,kind,name,feature,votes,blocked,evidence FROM patterns WHERE version=?",
            )?;
            let mut rows = query.query([PATTERN_VERSION])?;
            while let Some(row) = rows.next()? {
                if let Some(name) = named(&row.get::<_, String>(2)?) {
                    patterns.push(Pattern {
                        id: row.get(0)?,
                        kind: row.get(1)?,
                        name,
                        feature: row.get(3)?,
                        votes: row.get(4)?,
                        blocked: row.get(5)?,
                        evidence: row.get(6)?,
                    });
                }
            }
        }
        Ok(Self {
            db,
            patterns,
            session,
        })
    }

    pub fn quarantine_conflicts(
        &mut self,
        kind: &str,
        name: &'static str,
        feature: &[u8],
    ) -> rusqlite::Result<usize> {
        if named(name) != Some(name) || feature.is_empty() {
            return Ok(0);
        }
        let mut quarantined = 0usize;
        for p in &mut self.patterns {
            if p.kind == kind
                && p.name != name
                && !p.blocked
                && distance(&p.feature, feature) <= CONFLICT_DIST
            {
                p.blocked = true;
                self.db
                    .execute("UPDATE patterns SET blocked=1 WHERE id=?", [p.id])?;
                quarantined += 1;
            }
        }
        Ok(quarantined)
    }

    pub fn remember(
        &mut self,
        kind: &str,
        name: &'static str,
        feature: &[u8],
        round: u32,
        info: &str,
    ) -> rusqlite::Result<()> {
        if named(name) != Some(name) || feature.is_empty() {
            return Ok(());
        }
        let evidence = format!("{}:{round}", self.session);
        let mut has_conflict = false;
        for p in &self.patterns {
            if p.kind == kind && distance(&p.feature, feature) <= CONFLICT_DIST && p.name != name {
                has_conflict = true;
                break;
            }
        }
        let mut found = false;
        for p in &mut self.patterns {
            if p.kind != kind {
                continue;
            }
            let d = distance(&p.feature, feature);
            if has_conflict {
                if d <= CONFLICT_DIST {
                    if !p.blocked {
                        p.blocked = true;
                        self.db
                            .execute("UPDATE patterns SET blocked=1 WHERE id=?", [p.id])?;
                    }
                    if p.name == name && d <= MERGE_SAME_DIST {
                        found = true;
                    }
                }
            } else if p.name == name && d <= MERGE_SAME_DIST && !found {
                if p.evidence == evidence {
                    return Ok(());
                }
                found = true;
                p.votes += 1;
                p.evidence = evidence.clone();
                self.db.execute(
                    "UPDATE patterns SET votes=?, evidence=? WHERE id=?",
                    params![p.votes, evidence, p.id],
                )?;
            }
        }
        if !found {
            self.db.execute(
                "INSERT INTO patterns(kind,name,feature,votes,blocked,evidence,version) VALUES(?,?,?,?,?,?,?)",
                params![kind, name, feature, 1i64, has_conflict, evidence, PATTERN_VERSION],
            )?;
            self.patterns.push(Pattern {
                id: self.db.last_insert_rowid(),
                kind: kind.into(),
                name,
                feature: feature.into(),
                votes: 1,
                blocked: has_conflict,
                evidence,
            });
        }
        self.log(round, kind, name, info);
        Ok(())
    }

    pub fn identify(&self, kind: &str, feature: &[u8]) -> Option<&'static str> {
        let mut best = (f32::MAX, "");
        let mut second = f32::MAX;
        for p in &self.patterns {
            if p.kind != kind {
                continue;
            }
            let d = distance(&p.feature, feature);
            if p.blocked && d < BLOCKED_VETO_DIST {
                return None;
            }
            if p.blocked || p.votes < 2 {
                continue;
            }
            if d < best.0 {
                if p.name != best.1 {
                    second = best.0
                }
                best = (d, p.name);
            } else if p.name != best.1 {
                second = second.min(d)
            }
        }
        (best.0 < IDENTIFY_MAX_DIST && second - best.0 > IDENTIFY_MIN_MARGIN).then_some(best.1)
    }

    pub fn unknown(&self, round: u32, kind: &str, feature: &[u8]) {
        if feature.is_empty() {
            return;
        }
        let _ = self.db.execute(
            "INSERT OR IGNORE INTO unlabelled VALUES(?,?,?,?)",
            params![kind, feature, self.session, round],
        );
        let _ = self.db.execute(
            "DELETE FROM unlabelled WHERE rowid <= (SELECT max(rowid)-512 FROM unlabelled)",
            [],
        );
    }

    pub fn log(&self, round: u32, action: &str, name: &str, info: &str) {
        if let Err(err) = self.db.execute(
            "INSERT INTO observations(session,round,action,item,details) VALUES(?,?,?,?,?)",
            params![self.session, round, action, name, info],
        ) {
            eprintln!("[redvine] {err}");
        }
    }

    pub fn learned(&self) -> usize {
        self.patterns
            .iter()
            .filter(|p| p.votes >= 2 && !p.blocked)
            .count()
    }
    #[cfg(test)]
    pub fn check_recording(&self) {
        let uses: String = self
            .db
            .query_row(
                "SELECT details FROM observations WHERE action='use' AND item='矫饰'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(uses.contains("❀J"));
        let mut rows = self
            .db
            .prepare("SELECT details FROM observations WHERE action='play' ORDER BY rowid")
            .unwrap();
        let scores = rows
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|v| serde_json::from_str::<serde_json::Value>(&v.unwrap()).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(scores.len(), 2);
        for (s, expected) in scores.iter().zip([3168, 9600]) {
            assert_eq!(s["calculated"], expected);
            assert_eq!(s["observed"], expected);
        }
    }
}

#[test]
fn independent_evidence_persists_and_conflict_quarantines() {
    let mut lib = Library::init(Connection::open_in_memory().unwrap()).unwrap();
    let f = [0u8, 45, 255, 22, 74, 130, 85];
    for _ in 0..5 {
        lib.remember("contact", "特权", &f, 1, "手牌上限+1")
            .unwrap()
    }
    assert_eq!(lib.identify("contact", &f), None);
    let mut lib = Library::init(lib.db).unwrap();
    lib.remember("contact", "特权", &f, 1, "手牌上限+1")
        .unwrap();
    assert_eq!(lib.identify("contact", &f), Some("特权"));
    lib.log(1, "details", "特权", "手牌上限+1");
    lib.log(1, "trigger-context", "特权", "{}");
    let entries = load_entries(&lib.db).unwrap();
    assert!(entries[0].confirmed);
    assert_eq!(entries[0].detail, "手牌上限+1");
    assert_eq!(entries[0].uses, 1);
    assert_eq!(lib.identify("seal", &f), None);
    lib.remember("contact", "安可", &f, 2, "").unwrap();
    assert_eq!(lib.identify("contact", &f), None);
    assert_eq!(lib.learned(), 0);
    // Re-recording the first name on the same evidence after conflict must NEVER un-quarantine
    lib.remember("contact", "特权", &f, 1, "").unwrap();
    assert_eq!(lib.identify("contact", &f), None);
    assert!(lib.patterns.iter().all(|p| p.blocked));
    let entries = load_entries(&lib.db).unwrap();
    assert!(entries[0].blocked);
}

#[test]
fn clear_blocked_and_reset_library_manage_sqlite_file() {
    let dir = std::env::temp_dir().join(format!(
        "sp_redvine_mem_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut lib = Library::open(&dir).unwrap();
        let f1 = [10u8, 50, 90, 130, 170, 210];
        let f2 = [250u8, 10, 250, 10, 250, 10];
        lib.remember("contact", "特权", &f1, 1, "").unwrap();
        lib.remember("contact", "安可", &f1, 1, "").unwrap(); // creates conflict -> blocked
        lib.remember("contact", "辐射", &f2, 1, "").unwrap();
    }
    let before = entries(&dir).unwrap();
    assert!(before.iter().any(|e| e.blocked));
    let removed = clear_blocked(&dir).unwrap();
    assert!(removed >= 1);
    let after_unblock = entries(&dir).unwrap();
    assert!(!after_unblock.iter().any(|e| e.blocked));
    assert!(after_unblock.iter().any(|e| e.name == "辐射"));
    reset_library(&dir).unwrap();
    assert!(entries(&dir).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
