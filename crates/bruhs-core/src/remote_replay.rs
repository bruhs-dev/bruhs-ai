//! Best-effort, bounded resume index in the host's private state directory.
//! No credentials, historical message bodies or commands are written here.
use bruhs_sync::{Checkpoint, View};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::{
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_BYTES: u64 = 96 * 1024;
const MAX_AGE: Duration = Duration::from_secs(24 * 3600);
static DISK: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

#[derive(Serialize, Deserialize)]
struct Record {
    key: String,
    base: Checkpoint,
}

pub struct Replay {
    root: Option<PathBuf>,
    scope: String,
    last: Option<(Instant, String)>,
}
impl Replay {
    pub fn new(root: Option<&Path>, authority: &str, resource: &str) -> Self {
        let scope = format!(
            "{:x}",
            Sha256::digest(format!("bruhs-replay-v1\0{authority}\0{resource}"))
        );
        Self {
            root: root.map(Path::to_path_buf),
            scope,
            last: None,
        }
    }
    // 128 fixed slots bound the total to 12 MiB per root. Hash collisions
    // evict older entries. The full key must still match on a read.
    fn slot(&self, cursor: &str) -> Option<(PathBuf, String)> {
        if cursor.len() != 64 || !cursor.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let digest = Sha256::digest(format!("{}{cursor}", self.scope));
        let path = self
            .root
            .as_ref()?
            .join(format!("view-{:02x}.checkpoint", digest[0] % 128));
        Some((path, format!("{digest:x}")))
    }
    pub async fn lookup(&self, cursor: &str) -> Option<Checkpoint> {
        let (path, key) = self.slot(cursor)?;
        let permit = DISK.try_acquire().ok()?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let meta = std::fs::symlink_metadata(&path).ok()?;
            if !meta.is_file()
                || meta.len() > MAX_BYTES
                || meta.modified().ok()?.elapsed().ok()? > MAX_AGE
            {
                return None;
            }
            let mut data = Vec::new();
            std::fs::File::open(path)
                .ok()?
                .take(MAX_BYTES)
                .read_to_end(&mut data)
                .ok()?;
            let record: Record = serde_json::from_slice(&data).ok()?;
            (record.key == key).then_some(record.base)
        })
        .await
        .ok()
        .flatten()
    }
    pub fn remember(&mut self, view: &View) {
        if let Some(job) = self.save(view) {
            drop(job);
        }
    }
    fn save(&mut self, view: &View) -> Option<tokio::task::JoinHandle<Option<()>>> {
        if self
            .last
            .as_ref()
            .is_some_and(|(at, id)| id == view.cursor() || at.elapsed() < Duration::from_secs(1))
        {
            return None;
        }
        let (path, key) = self.slot(view.cursor())?;
        let permit = DISK.try_acquire().ok()?;
        let view = view.clone();
        self.last = Some((Instant::now(), view.cursor().to_owned()));
        Some(tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let root = path.parent()?;
            if !std::fs::symlink_metadata(root).ok()?.is_dir() {
                return None;
            }
            let data = serde_json::to_vec(&Record {
                key,
                base: view.checkpoint(),
            })
            .ok()?;
            if u64::try_from(data.len()).ok()? > MAX_BYTES {
                return None;
            }
            let mut file = bruhs_os::temp::NamedTempFile::new_in(root).ok()?;
            file.write_all(&data).ok()?;
            file.as_file().sync_all().ok()?;
            file.persist(path).ok()?;
            Some(())
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn remote_sync_restart_scopes_and_corruption() {
        let temp = bruhs_os::temp::tempdir().unwrap();
        let open = |scope| Replay::new(Some(temp.path()), scope, "thread");
        let view = View::encode(&"private content".repeat(200), 8192).unwrap();
        let cursor = view.cursor();
        open("phone").save(&view).unwrap().await.unwrap().unwrap();
        let fresh = open("phone");
        assert!(fresh.lookup(cursor).await.is_some());
        assert!(open("stranger").lookup(cursor).await.is_none());
        let (path, _) = fresh.slot(cursor).unwrap();
        let disk = std::fs::read_to_string(&path).unwrap();
        assert!(!disk.contains("private content") && !disk.contains("phone"));
        std::fs::write(path, b"incomplete").unwrap();
        assert!(fresh.lookup(cursor).await.is_none());
    }
}

#[cfg(test)]
#[tokio::test]
async fn remote_sync_broken_stream_resumes_then_resets_a_gap() {
    use bruhs_sync::Update;
    use std::cell::Cell;
    let original = View::encode(&"old", 1024).unwrap();
    let next = View::encode(&"current", 1024).unwrap();
    let attempt = Cell::new(0);
    let (tx, mut rx) = tokio::sync::mpsc::channel(3);
    bruhs_sync::follow(
        |cursor| {
            let n = attempt.replace(attempt.get() + 1);
            let event = match n {
                0 => {
                    assert!(cursor.is_empty());
                    original.initial("")
                }
                1 => {
                    assert_eq!(cursor, original.cursor());
                    Update::Current { id: "wrong".into() }
                }
                2 => {
                    assert!(cursor.is_empty());
                    next.initial("")
                }
                3 => {
                    assert_eq!(cursor, next.cursor());
                    Update::Revoked
                }
                _ => panic!("must not retry revocation"),
            };
            let data = format!(
                "event: {}\ndata: {}\n\n",
                bruhs_sync::EVENT,
                serde_json::to_string(&event).unwrap()
            );
            let response = axum::http::Response::builder()
                .header("content-type", "text/event-stream")
                .body(data)
                .unwrap();
            std::future::ready(Ok::<reqwest::Response, ()>(response.into()))
        },
        View::default(),
        1024,
        |_: &String| true,
        tx,
    )
    .await;
    assert_eq!(rx.recv().await, Some(Ok("old".into())));
    assert_eq!(rx.recv().await, Some(Ok("current".into())));
    assert_eq!(rx.recv().await, Some(Err(bruhs_sync::Error::Revoked)));
}
