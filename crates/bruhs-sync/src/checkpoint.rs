//! A durable base without a second copy of chat text. Only the new,
//! independently authorized projection can contribute bytes to a response.
use super::{Update, View};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Checkpoint {
    cursor: String,
    size: usize,
    left: Vec<String>,
    right: Vec<String>,
}

fn block(size: usize) -> usize {
    if size <= 32768 {
        512
    } else {
        4096
    }
}

impl View {
    pub fn checkpoint(&self) -> Checkpoint {
        let bytes = self.text.as_bytes();
        let width = block(bytes.len());
        let fingerprint = |chunk: &[u8]| fingerprint(&self.id, chunk);
        Checkpoint {
            cursor: self.id.clone(),
            size: bytes.len(),
            left: bytes.chunks_exact(width).map(fingerprint).collect(),
            right: bytes.rchunks_exact(width).map(fingerprint).collect(),
        }
    }
    pub fn resume(&self, cursor: &str, checkpoint: &Checkpoint) -> Update {
        if cursor != checkpoint.cursor
            || cursor == self.id
            || cursor.is_empty()
            || checkpoint.size > super::PROJECT_LIMIT
        {
            return self.initial(cursor);
        }
        let width = block(checkpoint.size);
        let bytes = self.text.as_bytes();
        let matches = |(data, id): &(&[u8], &String)| fingerprint(cursor, data) == **id;
        let mut keep = bytes
            .chunks_exact(width)
            .zip(&checkpoint.left)
            .take_while(matches)
            .count()
            * width;
        let mut tail = bytes
            .rchunks_exact(width)
            .zip(&checkpoint.right)
            .take_while(matches)
            .count()
            * width;
        let bound = bytes.len().min(checkpoint.size);
        if keep > bound {
            return self.initial(cursor);
        }
        tail = tail.min(bound - keep);
        while !self.text.is_char_boundary(keep) {
            keep -= 1;
        }
        while !self.text.is_char_boundary(bytes.len() - tail) {
            tail -= 1;
        }
        if keep + tail < 128 {
            return self.initial(cursor);
        }
        Update::Splice {
            base: cursor.into(),
            keep,
            tail,
            text: self.text[keep..bytes.len() - tail].to_owned(),
            id: self.id.clone(),
        }
    }
}

fn fingerprint(cursor: &str, data: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};
    let mut digest = Sha256::new();
    digest.update(cursor.as_bytes());
    digest.update(data);
    format!("{:x}", digest.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_sync_checkpoint_replays_only_current_bytes() {
        let common = "☕".repeat(850);
        let mut old = View::encode(&format!("{common}obsolete decision{common}"), 8192).unwrap();
        let current = format!("{common}granted{common}");
        let new = View::encode(&current, 8192).unwrap();
        let persisted = serde_json::to_string(&old.checkpoint()).unwrap();
        assert!(!persisted.contains("obsolete"));
        let checkpoint = serde_json::from_str(&persisted).unwrap();
        assert!(matches!(
            new.resume("other", &checkpoint),
            Update::Reset { .. }
        ));
        let patch = new.resume(old.cursor(), &checkpoint);
        assert!(
            matches!(&patch,Update::Splice{text,..} if text.len()<1024 && !text.contains("obsolete"))
        );
        assert_eq!(
            old.apply::<String>(patch, 8192, |_| true),
            Ok(Some(current))
        );
    }
}
