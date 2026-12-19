//! Line diffs: an LCS diff for tool inputs (Edit/Write before → after) and a
//! parser for `git diff` unified output.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Add,
    Remove,
}

/// One diff row with 1-based line numbers on the side(s) it exists on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_no: Option<usize>,
    pub new_no: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiffStats {
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// `@@ -a,b +c,d @@`, without the trailing function context.
    pub header: String,
    pub lines: Vec<DiffLine>,
}

/// One file of a unified diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    /// `None` for a new file (`--- /dev/null`).
    pub old_path: Option<String>,
    /// `None` for a deleted file (`+++ /dev/null`).
    pub new_path: Option<String>,
    pub hunks: Vec<Hunk>,
    pub is_binary: bool,
}

impl FileDiff {
    /// The new path, else the old one, else `""`.
    pub fn display_path(&self) -> &str {
        self.new_path
            .as_deref()
            .or(self.old_path.as_deref())
            .unwrap_or("")
    }

    pub fn is_added(&self) -> bool {
        self.old_path.is_none()
    }

    pub fn is_deleted(&self) -> bool {
        self.new_path.is_none()
    }

    pub fn stats(&self) -> DiffStats {
        let mut total = DiffStats::default();
        for hunk in &self.hunks {
            let s = stats(&hunk.lines);
            total.additions += s.additions;
            total.deletions += s.deletions;
        }
        total
    }
}

/// Above this many cells the O(n·m) table is skipped and a pairwise walk is
/// used instead; tool inputs are small so this rarely triggers.
pub const MAX_LCS_CELLS: usize = 4_000_000;

fn split_lines(s: &str) -> Vec<&str> {
    if s.is_empty() {
        Vec::new()
    } else {
        s.lines().collect()
    }
}

fn context(old_no: usize, new_no: usize, text: &str) -> DiffLine {
    DiffLine {
        kind: LineKind::Context,
        old_no: Some(old_no),
        new_no: Some(new_no),
        text: text.to_string(),
    }
}

fn removed(old_no: usize, text: &str) -> DiffLine {
    DiffLine {
        kind: LineKind::Remove,
        old_no: Some(old_no),
        new_no: None,
        text: text.to_string(),
    }
}

fn added(new_no: usize, text: &str) -> DiffLine {
    DiffLine {
        kind: LineKind::Add,
        old_no: None,
        new_no: Some(new_no),
        text: text.to_string(),
    }
}

/// Maximum edit distance attempted by Myers O(ND) before falling back to the
/// bounded DP table or pairwise walk.
const MAX_MYERS_D: usize = 2_048;

/// Longest-common-subsequence line diff. Shared lines become `Context`,
/// everything else `Remove`/`Add` with 1-based line numbers on each side.
pub fn lcs_diff(old: &str, new: &str) -> Vec<DiffLine> {
    let a = split_lines(old);
    let b = split_lines(new);
    let (total_a, total_b) = (a.len(), b.len());

    // Trim shared prefix and suffix first: unchanged files and local edits in
    // large files collapse to O(n + m) without allocating any DP/Myers state.
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (a_rest, b_rest) = (&a[prefix..], &b[prefix..]);
    let suffix = a_rest
        .iter()
        .rev()
        .zip(b_rest.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();

    let a_mid = &a_rest[..a_rest.len() - suffix];
    let b_mid = &b_rest[..b_rest.len() - suffix];
    let (n, m) = (a_mid.len(), b_mid.len());

    let mut out = Vec::with_capacity(total_a.max(total_b));
    out.extend(
        a[..prefix]
            .iter()
            .enumerate()
            .map(|(index, text)| context(index + 1, index + 1, text)),
    );

    if n == 0 {
        for (idx, text) in b_mid.iter().enumerate() {
            out.push(added(prefix + idx + 1, text));
        }
    } else if m == 0 {
        for (idx, text) in a_mid.iter().enumerate() {
            out.push(removed(prefix + idx + 1, text));
        }
    } else if n.saturating_mul(m) <= 16_384 {
        lcs_dp_flat(a_mid, b_mid, prefix, &mut out);
    } else if n.abs_diff(m) > MAX_MYERS_D || !myers_diff(a_mid, b_mid, prefix, &mut out) {
        if n.saturating_mul(m) <= MAX_LCS_CELLS {
            lcs_dp_flat(a_mid, b_mid, prefix, &mut out);
        } else {
            pairwise_into(a_mid, b_mid, prefix, &mut out);
        }
    }

    let suffix_old_start = total_a - suffix;
    let suffix_new_start = total_b - suffix;
    for idx in 0..suffix {
        out.push(context(
            suffix_old_start + idx + 1,
            suffix_new_start + idx + 1,
            a[suffix_old_start + idx],
        ));
    }
    out
}

/// Exact LCS via a single contiguous `Vec<u32>` table (1 allocation, L1/L2 friendly).
fn lcs_dp_flat(a: &[&str], b: &[&str], prefix: usize, out: &mut Vec<DiffLine>) {
    let (n, m) = (a.len(), b.len());
    let stride = m + 1;
    let mut dp = vec![0u32; (n + 1) * stride];
    for i in (0..n).rev() {
        let row = i * stride;
        let next_row = (i + 1) * stride;
        for j in (0..m).rev() {
            dp[row + j] = if a[i] == b[j] {
                dp[next_row + j + 1] + 1
            } else {
                dp[next_row + j].max(dp[row + j + 1])
            };
        }
    }

    let (mut i, mut j) = (0, 0);
    let (mut old_no, mut new_no) = (prefix, prefix);
    while i < n && j < m {
        if a[i] == b[j] {
            old_no += 1;
            new_no += 1;
            out.push(context(old_no, new_no, a[i]));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * stride + j] >= dp[i * stride + j + 1] {
            old_no += 1;
            out.push(removed(old_no, a[i]));
            i += 1;
        } else {
            new_no += 1;
            out.push(added(new_no, b[j]));
            j += 1;
        }
    }
    while i < n {
        old_no += 1;
        out.push(removed(old_no, a[i]));
        i += 1;
    }
    while j < m {
        new_no += 1;
        out.push(added(new_no, b[j]));
        j += 1;
    }
}

/// Optimal shortest-edit-script diff using Eugene Myers' O((N+M)D) algorithm.
/// Returns `false` if edit distance exceeds `MAX_MYERS_D` without mutating `out`.
/// The caller skips this search if the length difference alone exceeds the limit.
fn myers_diff(a: &[&str], b: &[&str], prefix: usize, out: &mut Vec<DiffLine>) -> bool {
    let (n, m) = (a.len(), b.len());
    debug_assert!(
        n.abs_diff(m) <= MAX_MYERS_D,
        "edit distance already exceeds the search limit"
    );
    let max_d = (n + m).min(MAX_MYERS_D);
    let offset = max_d;
    let mut v = vec![0usize; 2 * max_d + 1];
    let mut trace: Vec<Vec<usize>> = Vec::new();
    let mut found_d = None;

    'outer: for d in 0..=max_d {
        let low = offset - d;
        let high = offset + d;
        let mut diag = low;
        while diag <= high {
            let mut x = if d == 0 {
                0
            } else if diag == low || (diag != high && v[diag - 1] < v[diag + 1]) {
                v[diag + 1]
            } else {
                v[diag - 1] + 1
            };
            let mut y = (x + offset).saturating_sub(diag);
            while x < n && y < m && a[x] == b[y] {
                x += 1;
                y += 1;
            }
            v[diag] = x;
            if x >= n && y >= m {
                trace.push(v[low..=high].to_vec());
                found_d = Some(d);
                break 'outer;
            }
            diag += 2;
        }
        trace.push(v[low..=high].to_vec());
    }

    let Some(found_d) = found_d else {
        return false;
    };

    let mut rev_ops: Vec<DiffLine> = Vec::with_capacity(n.max(m) + found_d);
    let (mut x, mut y) = (n, m);
    for d in (1..=found_d).rev() {
        let prev = &trace[d - 1];
        let prev_base = offset - (d - 1);
        let low = offset - d;
        let high = offset + d;
        let diag = offset + x - y;
        let prev_diag = if diag == low
            || (diag != high && prev[diag - 1 - prev_base] < prev[diag + 1 - prev_base])
        {
            diag + 1
        } else {
            diag - 1
        };
        let prev_x = prev[prev_diag - prev_base];
        let prev_y = (prev_x + offset).saturating_sub(prev_diag);
        while x > prev_x && y > prev_y {
            rev_ops.push(context(prefix + x, prefix + y, a[x - 1]));
            x -= 1;
            y -= 1;
        }
        if x > prev_x {
            rev_ops.push(removed(prefix + x, a[x - 1]));
            x -= 1;
        } else {
            rev_ops.push(added(prefix + y, b[y - 1]));
            y -= 1;
        }
    }
    while x > 0 && y > 0 {
        rev_ops.push(context(prefix + x, prefix + y, a[x - 1]));
        x -= 1;
        y -= 1;
    }
    rev_ops.reverse();
    out.extend(rev_ops);
    true
}

fn pairwise_into(a: &[&str], b: &[&str], prefix: usize, out: &mut Vec<DiffLine>) {
    for idx in 0..a.len().max(b.len()) {
        match (a.get(idx), b.get(idx)) {
            (Some(x), Some(y)) if x == y => {
                out.push(context(prefix + idx + 1, prefix + idx + 1, x))
            }
            (x, y) => {
                if let Some(x) = x {
                    out.push(removed(prefix + idx + 1, x));
                }
                if let Some(y) = y {
                    out.push(added(prefix + idx + 1, y));
                }
            }
        }
    }
}

pub fn stats(lines: &[DiffLine]) -> DiffStats {
    let mut s = DiffStats::default();
    for line in lines {
        match line.kind {
            LineKind::Add => s.additions += 1,
            LineKind::Remove => s.deletions += 1,
            LineKind::Context => {}
        }
    }
    s
}

/// The ranges of a hunk header, `@@ -old_start,old_len +new_start,new_len @@`.
/// A missing length means 1; an unparsable start means 1, a length 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HunkRange {
    pub old_start: usize,
    pub old_len: usize,
    pub new_start: usize,
    pub new_len: usize,
}

/// Parse the ranges of a `@@ … @@` hunk header. Only the text between the
/// two `@@` markers is read: git appends the enclosing function after the
/// second one (`@@ -1,2 +1,2 @@ fn f() -> u8`), and its tokens are not ranges.
pub fn parse_hunk_header(header: &str) -> HunkRange {
    fn range(spec: &str) -> (usize, usize) {
        let mut parts = spec.splitn(2, ',');
        let start = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1);
        let len = match parts.next() {
            Some(n) => n.parse().unwrap_or(0),
            None => 1,
        };
        (start, len)
    }
    let mut out = HunkRange {
        old_start: 1,
        old_len: 0,
        new_start: 1,
        new_len: 0,
    };
    let ranges = header.trim_start().strip_prefix("@@").unwrap_or(header);
    let ranges = ranges.split("@@").next().unwrap_or(ranges);
    for part in ranges.split_whitespace() {
        if let Some(rest) = part.strip_prefix('-') {
            (out.old_start, out.old_len) = range(rest);
        } else if let Some(rest) = part.strip_prefix('+') {
            (out.new_start, out.new_len) = range(rest);
        }
    }
    out
}

/// Git C-quotes control characters and, by default, non-ASCII path bytes.
fn patch_path(raw: &str) -> String {
    let Some(encoded) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return raw.to_owned();
    };
    let mut bytes = encoded.bytes();
    let mut decoded = Vec::with_capacity(raw.len());
    while let Some(c) = bytes.next() {
        if c != b'\\' {
            decoded.push(c);
            continue;
        }
        let byte = match bytes.next() {
            Some(b'a') => 7,
            Some(b'b') => 8,
            Some(b't') => b'\t',
            Some(b'n') => b'\n',
            Some(b'v') => 11,
            Some(b'f') => 12,
            Some(b'r') => b'\r',
            Some(c @ (b'"' | b'\\')) => c,
            Some(a @ b'0'..=b'3') => {
                let (Some(b @ b'0'..=b'7'), Some(c @ b'0'..=b'7')) = (bytes.next(), bytes.next())
                else {
                    return raw.to_owned();
                };
                (a - b'0') * 64 + (b - b'0') * 8 + (c - b'0')
            }
            _ => return raw.to_owned(),
        };
        decoded.push(byte);
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn strip_prefix_path(raw: &str) -> Option<String> {
    let path = patch_path(raw.split('\t').next().unwrap_or(raw));
    if path == "/dev/null" {
        return None;
    }
    Some(
        path.strip_prefix("a/")
            .or_else(|| path.strip_prefix("b/"))
            .unwrap_or(&path)
            .to_owned(),
    )
}

fn header_paths(header: &str) -> (Option<String>, Option<String>) {
    let mut candidates = header.match_indices(' ').filter_map(|(i, _)| {
        let (a, b) = header.split_at(i);
        let b = &b[1..];
        (b.starts_with("b/") || b.starts_with("\"b/")).then_some((a, b))
    });
    // Unquoted filenames may themselves contain " b/". Prefer the split where
    // the two paths match. For renames the explicit metadata below is authoritative.
    let middle = header.len() / 2;
    let equal = header.split_at_checked(middle).and_then(|(a, rest)| {
        let b = rest.strip_prefix(' ')?;
        (strip_prefix_path(a) == strip_prefix_path(b)).then_some((a, b))
    });
    let pair = equal.or_else(|| candidates.next());
    pair.map_or_else(
        || (strip_prefix_path(header), None),
        |(a, b)| (strip_prefix_path(a), strip_prefix_path(b)),
    )
}

/// Parse `git diff` output into per-file hunks. Tolerates binary markers,
/// new/deleted files, renames and `\ No newline at end of file`.
///
/// Inside a hunk, a line is body until the header's line counts are used
/// up, so removing a line that starts with `-- ` (it shows as `--- …`) is a
/// removal, not a new file header.
pub fn parse_unified(text: &str) -> Vec<FileDiff> {
    parse_unified_with_rows(text, |_, _| {})
}

/// Like [`parse_unified`], also reporting each body row's zero-based input
/// line. Metadata and missing-newline markers do not consume source lines.
pub fn parse_unified_with_rows(
    text: &str,
    mut on_row: impl FnMut(usize, &DiffLine),
) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut cur: Option<FileDiff> = None;
    let mut hunk: Option<Hunk> = None;
    let (mut old_no, mut new_no) = (0usize, 0usize);
    let (mut old_left, mut new_left) = (0usize, 0usize);

    fn flush_hunk(cur: &mut Option<FileDiff>, hunk: &mut Option<Hunk>) {
        if let (Some(f), Some(h)) = (cur.as_mut(), hunk.take()) {
            f.hunks.push(h);
        }
    }

    for (index, line) in text.lines().enumerate() {
        let mut push = |h: &mut Hunk, row: DiffLine| {
            on_row(index, &row);
            h.lines.push(row);
        };
        if let Some(h) = hunk.as_mut() {
            if old_left > 0 {
                if let Some(t) = line.strip_prefix('-') {
                    push(h, removed(old_no, t));
                    old_no += 1;
                    old_left -= 1;
                    continue;
                }
            }
            if new_left > 0 {
                if let Some(t) = line.strip_prefix('+') {
                    push(h, added(new_no, t));
                    new_no += 1;
                    new_left -= 1;
                    continue;
                }
            }
        }
        if let Some(rest) = line.strip_prefix("diff --git ") {
            flush_hunk(&mut cur, &mut hunk);
            if let Some(f) = cur.take() {
                files.push(f);
            }
            let (a, b) = header_paths(rest);
            cur = Some(FileDiff {
                old_path: a,
                new_path: b,
                hunks: Vec::new(),
                is_binary: false,
            });
        } else if line.starts_with("deleted file mode ") {
            if let Some(f) = cur.as_mut() {
                f.new_path = None;
            }
        } else if line.starts_with("new file mode ") {
            if let Some(f) = cur.as_mut() {
                f.old_path = None;
            }
        } else if let Some(path) = line
            .strip_prefix("rename from ")
            .or_else(|| line.strip_prefix("copy from "))
        {
            if let Some(f) = cur.as_mut() {
                f.old_path = Some(patch_path(path));
            }
        } else if let Some(path) = line
            .strip_prefix("rename to ")
            .or_else(|| line.strip_prefix("copy to "))
        {
            if let Some(f) = cur.as_mut() {
                f.new_path = Some(patch_path(path));
            }
        } else if line.starts_with("Binary files") || line == "GIT binary patch" {
            if let Some(f) = cur.as_mut() {
                f.is_binary = true;
            }
        } else if let Some(rest) = line.strip_prefix("--- ") {
            if let Some(f) = cur.as_mut() {
                f.old_path = strip_prefix_path(rest);
            }
        } else if let Some(rest) = line.strip_prefix("+++ ") {
            if let Some(f) = cur.as_mut() {
                f.new_path = strip_prefix_path(rest);
            }
        } else if line.starts_with("@@") {
            flush_hunk(&mut cur, &mut hunk);
            let header = line
                .split(" @@")
                .next()
                .map_or_else(|| line.to_string(), |h| format!("{h} @@"));
            let range = parse_hunk_header(line);
            old_no = range.old_start;
            new_no = range.new_start;
            old_left = range.old_len;
            new_left = range.new_len;
            hunk = Some(Hunk {
                header,
                lines: Vec::new(),
            });
        } else if let Some(h) = hunk.as_mut() {
            if let Some(t) = line.strip_prefix('+') {
                push(h, added(new_no, t));
                new_no += 1;
                new_left = new_left.saturating_sub(1);
            } else if let Some(t) = line.strip_prefix('-') {
                push(h, removed(old_no, t));
                old_no += 1;
                old_left = old_left.saturating_sub(1);
            } else if let Some(t) = line.strip_prefix(' ') {
                push(h, context(old_no, new_no, t));
                old_no += 1;
                new_no += 1;
                old_left = old_left.saturating_sub(1);
                new_left = new_left.saturating_sub(1);
            }
            // Lines starting with `\` ("No newline at end of file") are ignored.
        }
    }
    flush_hunk(&mut cur, &mut hunk);
    if let Some(f) = cur.take() {
        files.push(f);
    }
    files
}

#[cfg(test)]
mod tests;
