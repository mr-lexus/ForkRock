//! Recover unchanged lines without modifying the patch used for Git actions.
use super::{clean, draw::diff::hunk};
use forkrock::git::git;
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const MAX_BLOBS: usize = 16;
const MAX_BYTES: usize = 16 * 1024 * 1024;

pub(super) fn original(root: &Path, id: &str, limit: usize, budget: &mut usize) -> Option<String> {
    if !(4..=64).contains(&id.len())
        || !id.bytes().all(|b| b.is_ascii_hexdigit())
        || id.bytes().all(|b| b == b'0')
        || *budget == 0
    {
        return None;
    }
    // Never open paths or pass revision expressions from a rendered patch.
    // Batch mode gives us the resolved object id, type and size before data.
    let mut child = git(root)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let result = (|| {
        writeln!(child.stdin.take()?, "{id}").ok()?;
        let mut reader = BufReader::new(child.stdout.take()?);
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let mut fields = header.split_whitespace();
        if !fields.next()?.starts_with(id) || fields.next()? != "blob" {
            return None;
        }
        let size = fields.next()?.parse::<usize>().ok()?;
        if size > limit || size > *budget {
            return None;
        }
        *budget -= size;
        let mut data = vec![0; size + 1]; // includes the batch delimiter
        reader.read_exact(&mut data).ok()?;
        let text = clean(std::str::from_utf8(&data[..size]).ok()?);
        *budget = budget.checked_sub(text.len().saturating_sub(size))?;
        Some(text)
    })();
    if result.is_none() {
        let _ = child.kill();
    }
    child.wait().ok()?.success().then_some(result).flatten()
}

// All gaps in a file share one immutable string and an index of line starts.
#[derive(Debug)]
struct Blob {
    text: String,
    offsets: Vec<u32>,
}

impl Blob {
    fn new(text: String, budget: &mut usize) -> Option<Self> {
        let count = text.lines().count();
        *budget = budget.checked_sub((count + 1) * size_of::<u32>())?;
        let mut offsets = Vec::with_capacity(count + 1);
        offsets.push(0);
        for line in text.split_inclusive('\n') {
            offsets.push(offsets.last()? + line.len() as u32);
        }
        Some(Self { text, offsets })
    }

    fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    fn line(&self, index: usize) -> &str {
        let start = self.offsets[index] as usize;
        let end = self.offsets[index + 1] as usize;
        self.text[start..end].trim_end_matches('\n')
    }
}

#[derive(Clone, Debug)]
pub(super) struct Gap {
    /// Original patch row before which the gap is displayed.
    pub insert: usize,
    /// One-based file numbers of the first unchanged line on each side.
    pub numbers: [usize; 2],
    len: usize,
    blob: Arc<Blob>,
}

impl Gap {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn line(&self, index: usize) -> &str {
        self.blob.line(self.numbers[0] - 1 + index)
    }
}

fn file_gaps(
    blob: Arc<Blob>,
    patch: &[String],
    start: usize,
    cancel: &AtomicBool,
) -> Option<Vec<Gap>> {
    let mut gaps = Vec::new();
    let mut consumed = [0usize; 2];
    let mut row = 0;
    let mut add = |row, consumed: [usize; 2], len| {
        if len > 0 {
            gaps.push(Gap {
                insert: start + row,
                numbers: consumed.map(|n| n + 1),
                len,
                blob: Arc::clone(&blob),
            });
        }
    };
    while row < patch.len() && patch[row].starts_with("@@ ") {
        let bounds = hunk(&patch[row])?;
        // Zero-length ranges identify the line before the insertion.
        let [old, new] = bounds.map(|(pos, count)| pos.checked_sub(usize::from(count > 0)));
        let before = [old?, new?];
        let skipped = before[0].checked_sub(consumed[0])?;
        if before[0] > blob.len() || before[1].checked_sub(consumed[1])? != skipped {
            return None;
        }
        add(row, consumed, skipped);
        consumed = before;
        row += 1;
        // Validate the entire hunk before exposing any of this file's gaps.
        let mut remaining = bounds.map(|(_, count)| count);
        while remaining != [0, 0] {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let line = patch.get(row)?;
            row += 1;
            let (advance, code) = match line.as_bytes().first() {
                Some(b'-') => ([1, 0], &line[1..]),
                Some(b'+') => ([0, 1], &line[1..]),
                Some(b' ') => ([1, 1], &line[1..]),
                None => ([1, 1], ""),    // diff.suppressBlankEmpty
                Some(b'\\') => continue, // No newline at end of file
                _ => return None,
            };
            if advance[0] != 0 && (consumed[0] >= blob.len() || blob.line(consumed[0]) != code) {
                return None;
            }
            for side in 0..2 {
                remaining[side] = remaining[side].checked_sub(advance[side])?;
                consumed[side] += advance[side];
            }
        }
        while patch.get(row).is_some_and(|s| s.starts_with("\\ ")) {
            row += 1;
        }
    }
    if patch
        .get(row)
        .is_some_and(|s| s.starts_with(['+', '-', ' ', '@']))
    {
        return None;
    }
    add(row, consumed, blob.len() - consumed[0]);
    Some(gaps)
}

pub(super) fn load(root: &Path, lines: &[String], cancel: &AtomicBool) -> Vec<Gap> {
    let mut gaps = Vec::new();
    let mut budget = MAX_BYTES;
    let mut blobs = MAX_BLOBS;
    let mut end = 0;
    for file in lines.chunk_by(|_, line| !line.starts_with("diff --git ")) {
        if cancel.load(Ordering::Relaxed) || blobs == 0 || budget == 0 {
            break;
        }
        let start = end;
        end += file.len();
        if !file[0].starts_with("diff --git ") {
            continue;
        }
        let Some(first) = file.iter().position(|s| s.starts_with("@@ -")) else {
            continue;
        };
        let [headers @ .., old, new] = &file[..first] else {
            continue;
        };
        if !old.starts_with("--- ")
            || !new.starts_with("+++ ")
            || old == "--- /dev/null"
            || new == "+++ /dev/null"
        {
            continue;
        }
        let Some((id, _)) = headers
            .iter()
            .find_map(|s| s.strip_prefix("index ")?.split_once(".."))
        else {
            continue;
        };
        blobs -= 1;
        if let Some(text) = original(root, id, MAX_BYTES, &mut budget)
            && let Some(blob) = Blob::new(text, &mut budget)
            && let Some(found) = file_gaps(Arc::new(blob), &file[first..], start + first, cancel)
        {
            gaps.extend(found);
        }
    }
    gaps
}

#[cfg(test)]
mod tests {
    use super::*;
    use forkrock::repository::output;

    #[test]
    fn reads_index_gaps_across_files_including_zero_length_ranges() -> anyhow::Result<()> {
        let repo = tempfile::tempdir()?;
        let root = repo.path();
        output(root, &["init", "--template=", "-b", "local"])?;
        let a = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";
        std::fs::write(root.join("a"), a)?;
        std::fs::write(root.join("b"), "\tтекст\n\nbase\nlast")?;
        output(root, &["add", "a", "b"])?;
        std::fs::write(
            root.join("a"),
            a.replace("two\n", "two\ninserted\n").replace("seven\n", ""),
        )?;
        std::fs::write(root.join("b"), "\tтекст\n\nbase\nchanged")?;
        let diff = String::from_utf8(output(
            root,
            &[
                "diff",
                "-U0",
                "--inter-hunk-context=0",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
            ],
        )?)?;
        let patch: Vec<_> = clean(&diff).lines().map(str::to_owned).collect();
        let gaps = load(root, &patch, &AtomicBool::new(false));
        assert_eq!(gaps.len(), 4);
        assert_eq!(gaps[0].numbers, [1, 1]);
        assert_eq!(gaps[0].len(), 2);
        assert!(patch[gaps[0].insert].starts_with("@@ -2,0 +3 @@"));
        assert_eq!(gaps[1].numbers, [3, 4]);
        assert_eq!(gaps[1].len(), 4);
        assert_eq!(gaps[1].line(3), "six");
        assert!(patch[gaps[1].insert].starts_with("@@ -7 +7,0 @@"));
        assert_eq!(gaps[2].numbers, [8, 8]);
        assert_eq!(gaps[2].len(), 3);
        assert_eq!(gaps[2].line(2), "ten");
        assert!(patch[gaps[2].insert].starts_with("diff --git "));
        assert_eq!(gaps[3].numbers, [1, 1]);
        assert_eq!(gaps[3].line(0), "\tтекст");
        assert_eq!(gaps[3].line(1), "");
        assert_eq!(gaps[3].line(2), "base");
        assert!(load(root, &patch, &AtomicBool::new(true)).is_empty());
        Ok(())
    }

    #[test]
    fn gaps_extend_beyond_syntax_limits_and_preserve_unterminated_tail() {
        let mut budget = MAX_BYTES;
        let text = "line\n".repeat(26_000) + "\nold\ncontext\ntail";
        let blob = Arc::new(Blob::new(text, &mut budget).unwrap());
        let patch = ["@@ -26001,3 +26001,3 @@", " ", "-old", "+new", " context"].map(String::from);
        let gaps = file_gaps(blob, &patch, 4, &AtomicBool::new(false)).unwrap();
        assert_eq!(gaps.len(), 2);
        assert_eq!(gaps[0].len(), 26_000);
        assert_eq!(gaps[0].line(25_999), "line");
        assert_eq!(gaps[1].insert, 4 + patch.len());
        assert_eq!(gaps[1].numbers, [26_004, 26_004]);
        assert_eq!(gaps[1].line(0), "tail");
    }

    #[test]
    fn mismatched_or_incomplete_patches_never_offer_context() {
        let mut budget = MAX_BYTES;
        let blob = Arc::new(Blob::new("one\ntwo\nthree\n".into(), &mut budget).unwrap());
        for patch in [
            "@@ -2 +2 @@\n-wrong\n+new",
            "@@ -2 +2 @@\n-two",
            "@@ -2 +3 @@\n-two\n+new",
            "@@ -2 +2 @@\n-two\n+new\n@@ -1 +1 @@\n-one\n+new",
            "@@ -99 +99 @@\n-two\n+new",
        ] {
            let rows: Vec<_> = patch.lines().map(str::to_owned).collect();
            assert!(file_gaps(blob.clone(), &rows, 0, &AtomicBool::new(false)).is_none());
        }
    }
}
