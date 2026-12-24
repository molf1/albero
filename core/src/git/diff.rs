// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

pub const MAX_CHANGED_FILES: usize = 1000;
pub const MAX_DIFF_BLOB_BYTES: usize = 512 * 1024;
pub const MAX_DIFF_LINES: usize = 10_000;
pub const MAX_DIFF_EDIT_DISTANCE: usize = 2_000;
pub const MAX_DIFF_OUTPUT_LINES: usize = 20_000;
pub const MAX_DIFF_OUTPUT_BYTES: usize = 1024 * 1024;
pub const DIFF_CONTEXT_LINES: usize = 3;
const HUNK_HEADER_OVERHEAD_BYTES: usize = 32;
const NO_NEWLINE_MARKER_BYTES: usize = b"\\ No newline at end of file\n".len();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileChangeKind {
    Added,
    Deleted,
    Modified,
    TypeChanged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: Vec<u8>,
    pub change_kind: FileChangeKind,
    pub old_mode: Option<u32>,
    pub new_mode: Option<u32>,
    pub old_oid: Option<String>,
    pub new_oid: Option<String>,
    pub old_size: Option<u64>,
    pub new_size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffComparison {
    RootAgainstEmptyTree,
    Parent { index: usize, parent_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitChanges {
    pub commit_id: String,
    pub comparison: DiffComparison,
    pub files: Vec<ChangedFile>,
    pub total_files: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub commit_id: String,
    pub parent_index: Option<usize>,
    pub path: Vec<u8>,
    pub change_kind: FileChangeKind,
    pub old_mode: Option<u32>,
    pub new_mode: Option<u32>,
    pub old_oid: Option<String>,
    pub new_oid: Option<String>,
    pub old_size: Option<u64>,
    pub new_size: Option<u64>,
    pub content: DiffContent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLimit {
    BlobBytes { limit: usize },
    Lines { limit: usize },
    EditDistance { limit: usize },
    OutputLines { limit: usize },
    OutputBytes { limit: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffContent {
    Text(TextDiff),
    Binary,
    UnsupportedText,
    Submodule,
    Oversized(DiffLimit),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextDiff {
    pub hunks: Vec<DiffHunk>,
    pub old_missing_final_newline: bool,
    pub new_missing_final_newline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHunk {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Context,
    Addition,
    Deletion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub content: String,
    pub has_newline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    content: String,
    has_newline: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edit {
    Equal { old_idx: usize, new_idx: usize },
    Delete { old_idx: usize },
    Insert { new_idx: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawKind {
    Context { old_idx: usize, new_idx: usize },
    Delete { old_idx: usize },
    Insert { new_idx: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawOp {
    kind: RawKind,
    old_before: u32,
    new_before: u32,
    old_no: Option<u32>,
    new_no: Option<u32>,
}

#[derive(Debug)]
pub(crate) enum TextDiffError {
    Binary,
    UnsupportedText,
    Oversized(DiffLimit),
    Canceled,
}

#[cfg(test)]
pub(crate) fn build_text_diff(
    old_bytes: &[u8],
    new_bytes: &[u8],
) -> Result<TextDiff, TextDiffError> {
    build_text_diff_cancellable(old_bytes, new_bytes, &|| false)
}

pub(crate) fn build_text_diff_cancellable(
    old_bytes: &[u8],
    new_bytes: &[u8],
    cancel: &dyn Fn() -> bool,
) -> Result<TextDiff, TextDiffError> {
    check_cancel(cancel)?;
    if old_bytes.len() > MAX_DIFF_BLOB_BYTES || new_bytes.len() > MAX_DIFF_BLOB_BYTES {
        return Err(TextDiffError::Oversized(DiffLimit::BlobBytes {
            limit: MAX_DIFF_BLOB_BYTES,
        }));
    }
    if old_bytes.contains(&0) || new_bytes.contains(&0) {
        return Err(TextDiffError::Binary);
    }
    let old_text = std::str::from_utf8(old_bytes).map_err(|_| TextDiffError::UnsupportedText)?;
    let new_text = std::str::from_utf8(new_bytes).map_err(|_| TextDiffError::UnsupportedText)?;
    check_cancel(cancel)?;

    let old_lines = split_lines(old_text);
    let new_lines = split_lines(new_text);
    if old_lines.len() > MAX_DIFF_LINES || new_lines.len() > MAX_DIFF_LINES {
        return Err(TextDiffError::Oversized(DiffLimit::Lines {
            limit: MAX_DIFF_LINES,
        }));
    }
    check_cancel(cancel)?;

    let edits = myers_edits(&old_lines, &new_lines, cancel)?;
    check_cancel(cancel)?;
    let edits = edits.ok_or(TextDiffError::Oversized(DiffLimit::EditDistance {
        limit: MAX_DIFF_EDIT_DISTANCE,
    }))?;
    let ops = build_ops(&edits);
    check_cancel(cancel)?;
    let ranges = hunk_ranges(&ops);
    let output_lines: usize = ranges.iter().map(|(start, end)| end - start).sum();
    if output_lines > MAX_DIFF_OUTPUT_LINES {
        return Err(TextDiffError::Oversized(DiffLimit::OutputLines {
            limit: MAX_DIFF_OUTPUT_LINES,
        }));
    }
    check_output_bytes(&ranges, &ops, &old_lines, &new_lines, cancel)?;
    check_cancel(cancel)?;

    let mut hunks = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        check_cancel(cancel)?;
        hunks.push(build_hunk(&ops[start..end], &old_lines, &new_lines));
    }
    check_cancel(cancel)?;

    Ok(TextDiff {
        hunks,
        old_missing_final_newline: old_lines.last().is_some_and(|line| !line.has_newline),
        new_missing_final_newline: new_lines.last().is_some_and(|line| !line.has_newline),
    })
}

fn check_cancel(cancel: &dyn Fn() -> bool) -> Result<(), TextDiffError> {
    if cancel() {
        Err(TextDiffError::Canceled)
    } else {
        Ok(())
    }
}

fn check_output_bytes(
    ranges: &[(usize, usize)],
    ops: &[RawOp],
    old_lines: &[Line],
    new_lines: &[Line],
    cancel: &dyn Fn() -> bool,
) -> Result<(), TextDiffError> {
    let mut total = 0usize;
    for &(start, end) in ranges {
        total = total.saturating_add(HUNK_HEADER_OVERHEAD_BYTES);
        if total > MAX_DIFF_OUTPUT_BYTES {
            return Err(TextDiffError::Oversized(DiffLimit::OutputBytes {
                limit: MAX_DIFF_OUTPUT_BYTES,
            }));
        }
        for op in &ops[start..end] {
            check_cancel(cancel)?;
            let (content_len, has_newline) = match op.kind {
                RawKind::Context { old_idx, .. } | RawKind::Delete { old_idx } => {
                    let line = &old_lines[old_idx];
                    (line.content.len(), line.has_newline)
                }
                RawKind::Insert { new_idx } => {
                    let line = &new_lines[new_idx];
                    (line.content.len(), line.has_newline)
                }
            };
            total = total.saturating_add(content_len).saturating_add(2);
            if !has_newline {
                total = total.saturating_add(NO_NEWLINE_MARKER_BYTES);
            }
            if total > MAX_DIFF_OUTPUT_BYTES {
                return Err(TextDiffError::Oversized(DiffLimit::OutputBytes {
                    limit: MAX_DIFF_OUTPUT_BYTES,
                }));
            }
        }
    }
    Ok(())
}

fn split_lines(text: &str) -> Vec<Line> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        match bytes[start..].iter().position(|&byte| byte == b'\n') {
            Some(offset) => {
                let end = start + offset;
                lines.push(Line {
                    content: text[start..end].to_owned(),
                    has_newline: true,
                });
                start = end + 1;
            }
            None => {
                lines.push(Line {
                    content: text[start..].to_owned(),
                    has_newline: false,
                });
                break;
            }
        }
    }
    lines
}

fn myers_edits(
    old: &[Line],
    new: &[Line],
    cancel: &dyn Fn() -> bool,
) -> Result<Option<Vec<Edit>>, TextDiffError> {
    check_cancel(cancel)?;
    let n = old.len() as isize;
    let m = new.len() as isize;
    let max = (n + m) as usize;
    let offset = (max + 1) as isize;
    let mut v = vec![0isize; 2 * max + 3];

    let mut x0 = 0isize;
    let mut y0 = 0isize;
    while x0 < n && y0 < m && old[x0 as usize] == new[y0 as usize] {
        x0 += 1;
        y0 += 1;
    }
    v[offset as usize] = x0;

    if x0 >= n && y0 >= m {
        let mut edits = Vec::with_capacity(old.len());
        for index in 0..old.len() {
            edits.push(Edit::Equal {
                old_idx: index,
                new_idx: index,
            });
        }
        return Ok(Some(edits));
    }

    let mut trace: Vec<Vec<isize>> = vec![vec![x0]];
    let mut found = None;
    let loop_limit = max.min(MAX_DIFF_EDIT_DISTANCE);
    for d in 1..=loop_limit {
        check_cancel(cancel)?;
        let d_i = d as isize;
        for (inner, k) in (-d_i..=d_i).step_by(2).enumerate() {
            if inner.is_multiple_of(64) {
                check_cancel(cancel)?;
            }
            let idx = (k + offset) as usize;
            let down = k == -d_i
                || (k != d_i && v[(k - 1 + offset) as usize] < v[(k + 1 + offset) as usize]);
            let mut x = if down {
                v[(k + 1 + offset) as usize]
            } else {
                v[(k - 1 + offset) as usize] + 1
            };
            let mut y = x - k;
            while x < n && y < m && old[x as usize] == new[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x >= n && y >= m {
                found = Some(d);
                break;
            }
        }
        if found.is_some() {
            break;
        }
        let mut snapshot = Vec::with_capacity(2 * d + 1);
        for k in -d_i..=d_i {
            snapshot.push(v[(k + offset) as usize]);
        }
        trace.push(snapshot);
    }

    let Some(found) = found else {
        return Ok(None);
    };
    check_cancel(cancel)?;
    let mut x = n;
    let mut y = m;
    let mut reversed = Vec::new();

    for d in (1..=found).rev() {
        let d_i = d as isize;
        let prev_lo = -(d_i - 1);
        let snapshot = &trace[d - 1];
        let get = |k: isize| snapshot[(k - prev_lo) as usize];
        let k = x - y;
        let down = k == -d_i || (k != d_i && get(k - 1) < get(k + 1));
        if down {
            let prev_x = get(k + 1);
            let prev_y = prev_x - (k + 1);
            while x > prev_x {
                x -= 1;
                y -= 1;
                reversed.push(Edit::Equal {
                    old_idx: x as usize,
                    new_idx: y as usize,
                });
            }
            reversed.push(Edit::Insert {
                new_idx: prev_y as usize,
            });
            x = prev_x;
            y = prev_y;
        } else {
            let prev_x = get(k - 1);
            let prev_y = prev_x - (k - 1);
            while x > prev_x + 1 {
                x -= 1;
                y -= 1;
                reversed.push(Edit::Equal {
                    old_idx: x as usize,
                    new_idx: y as usize,
                });
            }
            reversed.push(Edit::Delete {
                old_idx: prev_x as usize,
            });
            x = prev_x;
            y = prev_y;
        }
    }

    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        reversed.push(Edit::Equal {
            old_idx: x as usize,
            new_idx: y as usize,
        });
    }
    reversed.reverse();
    Ok(Some(reversed))
}

fn build_ops(edits: &[Edit]) -> Vec<RawOp> {
    let mut ops = Vec::with_capacity(edits.len());
    let mut old_line = 1u32;
    let mut new_line = 1u32;
    for edit in edits {
        match *edit {
            Edit::Equal { old_idx, new_idx } => {
                ops.push(RawOp {
                    kind: RawKind::Context { old_idx, new_idx },
                    old_before: old_line,
                    new_before: new_line,
                    old_no: Some(old_line),
                    new_no: Some(new_line),
                });
                old_line += 1;
                new_line += 1;
            }
            Edit::Delete { old_idx } => {
                ops.push(RawOp {
                    kind: RawKind::Delete { old_idx },
                    old_before: old_line,
                    new_before: new_line,
                    old_no: Some(old_line),
                    new_no: None,
                });
                old_line += 1;
            }
            Edit::Insert { new_idx } => {
                ops.push(RawOp {
                    kind: RawKind::Insert { new_idx },
                    old_before: old_line,
                    new_before: new_line,
                    old_no: None,
                    new_no: Some(new_line),
                });
                new_line += 1;
            }
        }
    }
    ops
}

fn is_context(op: &RawOp) -> bool {
    matches!(op.kind, RawKind::Context { .. })
}

fn hunk_ranges(ops: &[RawOp]) -> Vec<(usize, usize)> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut index = 0;
    while index < ops.len() {
        if is_context(&ops[index]) {
            index += 1;
            continue;
        }
        let change_start = index;
        while index < ops.len() && !is_context(&ops[index]) {
            index += 1;
        }
        let change_end = index;
        let start = change_start.saturating_sub(DIFF_CONTEXT_LINES);
        let end = (change_end + DIFF_CONTEXT_LINES).min(ops.len());
        if let Some(last) = ranges.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
            continue;
        }
        ranges.push((start, end));
    }
    ranges
}

fn build_hunk(ops: &[RawOp], old_lines: &[Line], new_lines: &[Line]) -> DiffHunk {
    let old_count = ops
        .iter()
        .filter(|op| matches!(op.kind, RawKind::Context { .. } | RawKind::Delete { .. }))
        .count() as u32;
    let new_count = ops
        .iter()
        .filter(|op| matches!(op.kind, RawKind::Context { .. } | RawKind::Insert { .. }))
        .count() as u32;
    let old_start = if old_count > 0 {
        ops.iter().find_map(|op| op.old_no).unwrap_or(1)
    } else {
        ops.first().map_or(0, |op| op.old_before.saturating_sub(1))
    };
    let new_start = if new_count > 0 {
        ops.iter().find_map(|op| op.new_no).unwrap_or(1)
    } else {
        ops.first().map_or(0, |op| op.new_before.saturating_sub(1))
    };

    let lines = ops
        .iter()
        .map(|op| match op.kind {
            RawKind::Context { old_idx, new_idx } => {
                let line = &old_lines[old_idx];
                debug_assert_eq!(line, &new_lines[new_idx]);
                DiffLine {
                    kind: DiffLineKind::Context,
                    old_line: op.old_no,
                    new_line: op.new_no,
                    content: line.content.clone(),
                    has_newline: line.has_newline,
                }
            }
            RawKind::Delete { old_idx } => {
                let line = &old_lines[old_idx];
                DiffLine {
                    kind: DiffLineKind::Deletion,
                    old_line: op.old_no,
                    new_line: None,
                    content: line.content.clone(),
                    has_newline: line.has_newline,
                }
            }
            RawKind::Insert { new_idx } => {
                let line = &new_lines[new_idx];
                DiffLine {
                    kind: DiffLineKind::Addition,
                    old_line: None,
                    new_line: op.new_no,
                    content: line.content.clone(),
                    has_newline: line.has_newline,
                }
            }
        })
        .collect();

    DiffHunk {
        old_start,
        old_lines: old_count,
        new_start,
        new_lines: new_count,
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_diff(old: &str, new: &str) -> TextDiff {
        build_text_diff(old.as_bytes(), new.as_bytes()).unwrap()
    }

    fn apply_hunks(old: &str, text: &TextDiff) -> String {
        let mut old_lines: Vec<&str> = old
            .split_inclusive('\n')
            .map(|line| line.trim_end_matches('\n'))
            .collect();
        if old.is_empty() {
            old_lines.clear();
        }
        let mut output = Vec::new();
        let mut consumed = 0usize;
        for hunk in &text.hunks {
            let old_start = if hunk.old_lines == 0 {
                hunk.old_start as usize
            } else {
                hunk.old_start.saturating_sub(1) as usize
            };
            while consumed < old_start {
                output.push(old_lines[consumed].to_owned());
                consumed += 1;
            }
            for line in &hunk.lines {
                match line.kind {
                    DiffLineKind::Context => {
                        assert_eq!(old_lines[consumed], line.content);
                        consumed += 1;
                        output.push(line.content.clone());
                    }
                    DiffLineKind::Deletion => {
                        assert_eq!(old_lines[consumed], line.content);
                        consumed += 1;
                    }
                    DiffLineKind::Addition => output.push(line.content.clone()),
                }
            }
        }
        while consumed < old_lines.len() {
            output.push(old_lines[consumed].to_owned());
            consumed += 1;
        }
        let mut result = output.join("\n");
        if !output.is_empty() && !new_has_no_final_newline(text) {
            result.push('\n');
        }
        result
    }

    fn new_has_no_final_newline(text: &TextDiff) -> bool {
        text.new_missing_final_newline
    }

    #[test]
    fn identical_text_has_no_hunks() {
        let diff = text_diff("a\nb\n", "a\nb\n");
        assert!(diff.hunks.is_empty());
        assert!(!diff.old_missing_final_newline);
        assert!(!diff.new_missing_final_newline);
    }

    #[test]
    fn addition_to_empty_file_has_zero_old_range() {
        let diff = text_diff("", "a\nb\n");
        assert_eq!(diff.hunks.len(), 1);
        let hunk = &diff.hunks[0];
        assert_eq!((hunk.old_start, hunk.old_lines), (0, 0));
        assert_eq!((hunk.new_start, hunk.new_lines), (1, 2));
        assert_eq!(hunk.lines.len(), 2);
        assert_eq!(hunk.lines[0].old_line, None);
        assert_eq!(hunk.lines[0].new_line, Some(1));
        assert_eq!(hunk.lines[0].kind, DiffLineKind::Addition);
        assert_eq!(hunk.lines[1].new_line, Some(2));
    }

    #[test]
    fn deletion_to_empty_file_has_zero_new_range() {
        let diff = text_diff("a\nb\n", "");
        assert_eq!(diff.hunks.len(), 1);
        let hunk = &diff.hunks[0];
        assert_eq!((hunk.old_start, hunk.old_lines), (1, 2));
        assert_eq!((hunk.new_start, hunk.new_lines), (0, 0));
        assert_eq!(hunk.lines.len(), 2);
        assert_eq!(hunk.lines[0].old_line, Some(1));
        assert_eq!(hunk.lines[0].new_line, None);
        assert_eq!(hunk.lines[0].kind, DiffLineKind::Deletion);
    }

    #[test]
    fn modification_produces_accurate_lines_and_numbers() {
        let old = "a\nb\nc\n";
        let new = "a\nx\nc\n";
        let diff = text_diff(old, new);
        assert_eq!(diff.hunks.len(), 1);
        let hunk = &diff.hunks[0];
        assert_eq!(
            (
                hunk.old_start,
                hunk.old_lines,
                hunk.new_start,
                hunk.new_lines
            ),
            (1, 3, 1, 3)
        );
        let summary: Vec<(DiffLineKind, Option<u32>, Option<u32>, &str)> = hunk
            .lines
            .iter()
            .map(|line| {
                (
                    line.kind,
                    line.old_line,
                    line.new_line,
                    line.content.as_str(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (DiffLineKind::Context, Some(1), Some(1), "a"),
                (DiffLineKind::Deletion, Some(2), None, "b"),
                (DiffLineKind::Addition, None, Some(2), "x"),
                (DiffLineKind::Context, Some(3), Some(3), "c"),
            ]
        );
        assert_eq!(apply_hunks(old, &diff), new);
    }

    #[test]
    fn multiple_hunks_and_large_context_gaps_reconstruct_new_text() {
        let old: String = (1..=40).map(|line| format!("line {line}\n")).collect();
        let new = old
            .replace("line 2\n", "changed 2\n")
            .replace("line 35\n", "changed 35\n");
        let diff = text_diff(&old, &new);
        assert_eq!(diff.hunks.len(), 2);
        assert_eq!(diff.hunks[0].old_start, 1);
        assert_eq!(diff.hunks[0].new_start, 1);
        assert_eq!(diff.hunks[1].old_start, 32);
        assert_eq!(diff.hunks[1].new_start, 32);
        assert_eq!(apply_hunks(&old, &diff), new);

        let close_old = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nm\n";
        let close_new = "a\nb\nc\nd\nE\nf\ng\nh\ni\nj\nK\nl\nm\n";
        let close = text_diff(close_old, close_new);
        assert_eq!(close.hunks.len(), 1);
        assert_eq!(apply_hunks(close_old, &close), close_new);
    }

    #[test]
    fn missing_final_newline_is_preserved_and_reported() {
        let diff = text_diff("a\nb", "a\nb\nc\n");
        assert!(diff.old_missing_final_newline);
        assert!(!diff.new_missing_final_newline);
        let lines: Vec<_> = diff
            .hunks
            .iter()
            .flat_map(|hunk| hunk.lines.iter())
            .collect();
        assert!(lines.iter().any(|line| line.kind == DiffLineKind::Deletion
            && !line.has_newline
            && line.content == "b"));
        assert!(lines.iter().any(|line| line.kind == DiffLineKind::Addition
            && line.has_newline
            && line.content == "b"));
        assert!(
            lines
                .iter()
                .any(|line| line.kind == DiffLineKind::Addition && line.content == "c")
        );
        assert_eq!(apply_hunks("a\nb", &diff), "a\nb\nc\n");
    }

    #[test]
    fn crlf_content_is_preserved_faithfully() {
        let diff = text_diff("a\r\nb\r\n", "a\r\nc\r\n");
        let deleted = diff.hunks[0]
            .lines
            .iter()
            .find(|line| line.kind == DiffLineKind::Deletion)
            .unwrap();
        let added = diff.hunks[0]
            .lines
            .iter()
            .find(|line| line.kind == DiffLineKind::Addition)
            .unwrap();
        assert_eq!(deleted.content, "b\r");
        assert_eq!(added.content, "c\r");
    }

    #[test]
    fn binary_unsupported_and_oversized_inputs_are_explicit() {
        assert!(matches!(
            build_text_diff(b"a\0b", b"a\0c"),
            Err(TextDiffError::Binary)
        ));
        assert!(matches!(
            build_text_diff(&[0xff, 0xfe], b"ok"),
            Err(TextDiffError::UnsupportedText)
        ));
        let huge = vec![b'a'; MAX_DIFF_BLOB_BYTES + 1];
        assert!(matches!(
            build_text_diff(&huge, b""),
            Err(TextDiffError::Oversized(DiffLimit::BlobBytes { .. }))
        ));
        let too_many_lines = "x\n".repeat(MAX_DIFF_LINES + 1);
        assert!(matches!(
            build_text_diff(too_many_lines.as_bytes(), b""),
            Err(TextDiffError::Oversized(DiffLimit::Lines { .. }))
        ));
        let old = vec![b'a'; MAX_DIFF_BLOB_BYTES];
        let new = vec![b'b'; MAX_DIFF_BLOB_BYTES];
        match build_text_diff(&old, &new) {
            Err(TextDiffError::Oversized(DiffLimit::OutputBytes { limit })) => {
                assert_eq!(limit, MAX_DIFF_OUTPUT_BYTES);
            }
            other => panic!("expected output-byte limit error, got {other:?}"),
        }
    }

    #[test]
    fn very_long_lines_are_preserved_faithfully() {
        let old_line = "a".repeat(64 * 1024);
        let new_line = "b".repeat(64 * 1024);
        let old = format!("{old_line}\n");
        let new = format!("{new_line}\n");
        let diff = text_diff(&old, &new);
        let hunk = &diff.hunks[0];
        assert_eq!(hunk.lines.len(), 2);
        assert_eq!(hunk.lines[0].kind, DiffLineKind::Deletion);
        assert_eq!(hunk.lines[0].content.len(), 64 * 1024);
        assert_eq!(hunk.lines[0].content, old_line);
        assert_eq!(hunk.lines[1].kind, DiffLineKind::Addition);
        assert_eq!(hunk.lines[1].content, new_line);
        assert_eq!(apply_hunks(&old, &diff), new);
    }

    #[test]
    fn cancellation_interrupts_expensive_synthetic_diff() {
        use std::cell::Cell;

        let old: String = (0..1500).map(|index| format!("old-{index}\n")).collect();
        let new: String = (0..1500).map(|index| format!("new-{index}\n")).collect();
        let checks = Cell::new(0usize);
        let cancel = || {
            let next = checks.get() + 1;
            checks.set(next);
            next >= 20
        };
        let result = build_text_diff_cancellable(old.as_bytes(), new.as_bytes(), &cancel);
        assert!(matches!(result, Err(TextDiffError::Canceled)));
        assert_eq!(checks.get(), 20);
    }
}
