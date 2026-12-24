use serde::{Deserialize, Serialize};

/* ============================ 2-Way Diff ============================ */

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareOptions {
    #[serde(default)]
    pub ignore_whitespace: bool,
    #[serde(default)]
    pub ignore_case: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlineSegment {
    pub text: String,
    pub changed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffRowKind {
    Equal,
    Insert,
    Delete,
    Replace,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffRow {
    pub kind: DiffRowKind,
    pub left_no: Option<usize>,
    pub right_no: Option<usize>,
    pub left_text: String,
    pub right_text: String,
    pub left_segments: Option<Vec<InlineSegment>>,
    pub right_segments: Option<Vec<InlineSegment>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HunkRange {
    pub id: usize,
    pub start_row: usize,
    pub end_row: usize,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DiffStats {
    pub hunks: usize,
    pub inserts: usize,
    pub deletes: usize,
    pub modifies: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareTextResult {
    pub rows: Vec<DiffRow>,
    pub hunks: Vec<HunkRange>,
    pub stats: DiffStats,
    pub left_lines: usize,
    pub right_lines: usize,
    pub fast_fallback: bool,
}

#[derive(Debug, Clone)]
enum Op {
    Equal(usize, usize),
    Delete(usize),
    Insert(usize),
}

fn normalize(line: &str, opts: &CompareOptions) -> String {
    let mut s = line.to_string();
    if opts.ignore_whitespace {
        s = s.chars().filter(|c| !c.is_whitespace()).collect();
    }
    if opts.ignore_case {
        s = s.to_lowercase();
    }
    s
}

fn myers(a: &[String], b: &[String]) -> (Vec<Op>, bool) {
    let n = a.len();
    let m = b.len();
    if n == 0 {
        return ((0..m).map(Op::Insert).collect(), false);
    }
    if m == 0 {
        return ((0..n).map(Op::Delete).collect(), false);
    }
    // 大文件降级：避免极端内存/耗时拖死 UI 线程。
    if n + m > 6000 || n.saturating_mul(m) > 6_000_000 {
        let mut ops = Vec::with_capacity(n + m);
        ops.extend((0..n).map(Op::Delete));
        ops.extend((0..m).map(Op::Insert));
        return (ops, true);
    }

    let max = (n + m) as isize;
    let offset = max as usize;
    let mut v = vec![0isize; 2 * max as usize + 1];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found_d = max;

    'outer: for d in 0..=max {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            let idx = (offset as isize + k) as usize;
            let mut x = if k == -d || (k != d && v[idx - 1] < v[idx + 1]) {
                v[idx + 1]
            } else {
                v[idx - 1] + 1
            };
            let mut y = x - k;
            while x < n as isize && y < m as isize && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x >= n as isize && y >= m as isize {
                found_d = d;
                break 'outer;
            }
            k += 2;
        }
    }

    let mut rev: Vec<Op> = Vec::new();
    let mut x = n as isize;
    let mut y = m as isize;
    for d in (0..=found_d).rev() {
        let vd = &trace[d as usize];
        let k = x - y;
        let idx = (offset as isize + k) as usize;
        let prev_k = if d == 0 {
            0
        } else if k == -d || (k != d && vd[idx - 1] < vd[idx + 1]) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = if d == 0 {
            0
        } else {
            vd[(offset as isize + prev_k) as usize]
        };
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
            rev.push(Op::Equal(x as usize, y as usize));
        }
        if d > 0 {
            if x == prev_x {
                y -= 1;
                rev.push(Op::Insert(y as usize));
            } else {
                x -= 1;
                rev.push(Op::Delete(x as usize));
            }
        }
    }
    rev.reverse();
    (rev, false)
}

fn inline_segments(left: &str, right: &str) -> (Vec<InlineSegment>, Vec<InlineSegment>) {
    let lc: Vec<char> = left.chars().collect();
    let rc: Vec<char> = right.chars().collect();
    let mut prefix = 0;
    while prefix < lc.len() && prefix < rc.len() && lc[prefix] == rc[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < lc.len().saturating_sub(prefix)
        && suffix < rc.len().saturating_sub(prefix)
        && lc[lc.len() - 1 - suffix] == rc[rc.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let build = |chars: &[char]| -> Vec<InlineSegment> {
        let mut out = Vec::new();
        if prefix > 0 {
            out.push(InlineSegment {
                text: chars[..prefix].iter().collect(),
                changed: false,
            });
        }
        let mid_end = chars.len() - suffix;
        if mid_end > prefix {
            out.push(InlineSegment {
                text: chars[prefix..mid_end].iter().collect(),
                changed: true,
            });
        }
        if suffix > 0 {
            out.push(InlineSegment {
                text: chars[mid_end..].iter().collect(),
                changed: false,
            });
        }
        out
    };
    (build(&lc), build(&rc))
}

pub fn compare_text(
    left_text: &str,
    right_text: &str,
    opts: &CompareOptions,
) -> CompareTextResult {
    let left_lines: Vec<String> = left_text
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();
    let right_lines: Vec<String> = right_text
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();

    // 去掉相同前后缀，降低 Myers 规模。
    let mut prefix = 0;
    let mut suffix = 0;
    let lkeys: Vec<String> = left_lines.iter().map(|l| normalize(l, opts)).collect();
    let rkeys: Vec<String> = right_lines.iter().map(|l| normalize(l, opts)).collect();
    while prefix < lkeys.len() && prefix < rkeys.len() && lkeys[prefix] == rkeys[prefix] {
        prefix += 1;
    }
    while suffix < lkeys.len().saturating_sub(prefix)
        && suffix < rkeys.len().saturating_sub(prefix)
        && lkeys[lkeys.len() - 1 - suffix] == rkeys[rkeys.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let a_mid = &lkeys[prefix..lkeys.len() - suffix];
    let b_mid = &rkeys[prefix..rkeys.len() - suffix];
    let (mid_ops, fast_fallback) = myers(a_mid, b_mid);
    let mut ops = Vec::with_capacity(left_lines.len() + right_lines.len());
    for i in 0..prefix {
        ops.push(Op::Equal(i, i));
    }
    for op in mid_ops {
        ops.push(match op {
            Op::Equal(x, y) => Op::Equal(x + prefix, y + prefix),
            Op::Delete(x) => Op::Delete(x + prefix),
            Op::Insert(y) => Op::Insert(y + prefix),
        });
    }
    for i in 0..suffix {
        ops.push(Op::Equal(
            left_lines.len() - suffix + i,
            right_lines.len() - suffix + i,
        ));
    }

    let mut rows: Vec<DiffRow> = Vec::new();
    let mut i = 0usize;
    while i < ops.len() {
        match ops[i] {
            Op::Equal(x, y) => {
                rows.push(DiffRow {
                    kind: DiffRowKind::Equal,
                    left_no: Some(x + 1),
                    right_no: Some(y + 1),
                    left_text: left_lines[x].clone(),
                    right_text: right_lines[y].clone(),
                    left_segments: None,
                    right_segments: None,
                });
                i += 1;
            }
            _ => {
                let mut dels = Vec::new();
                let mut ins = Vec::new();
                while i < ops.len() {
                    match ops[i] {
                        Op::Equal(_, _) => break,
                        Op::Delete(x) => {
                            dels.push(x);
                            i += 1;
                        }
                        Op::Insert(y) => {
                            ins.push(y);
                            i += 1;
                        }
                    }
                }
                let pair = dels.len().min(ins.len());
                for k in 0..pair {
                    let l = &left_lines[dels[k]];
                    let r = &right_lines[ins[k]];
                    let (ls, rs) = if l.chars().count() > 10_000 || r.chars().count() > 10_000 {
                        (None, None)
                    } else {
                        let (a, b) = inline_segments(l, r);
                        (Some(a), Some(b))
                    };
                    rows.push(DiffRow {
                        kind: DiffRowKind::Replace,
                        left_no: Some(dels[k] + 1),
                        right_no: Some(ins[k] + 1),
                        left_text: l.clone(),
                        right_text: r.clone(),
                        left_segments: ls,
                        right_segments: rs,
                    });
                }
                for &x in &dels[pair..] {
                    rows.push(DiffRow {
                        kind: DiffRowKind::Delete,
                        left_no: Some(x + 1),
                        right_no: None,
                        left_text: left_lines[x].clone(),
                        right_text: String::new(),
                        left_segments: None,
                        right_segments: None,
                    });
                }
                for &y in &ins[pair..] {
                    rows.push(DiffRow {
                        kind: DiffRowKind::Insert,
                        left_no: None,
                        right_no: Some(y + 1),
                        left_text: String::new(),
                        right_text: right_lines[y].clone(),
                        left_segments: None,
                        right_segments: None,
                    });
                }
            }
        }
    }

    let mut hunks = Vec::new();
    let mut stats = DiffStats::default();
    for r in &rows {
        match r.kind {
            DiffRowKind::Insert => stats.inserts += 1,
            DiffRowKind::Delete => stats.deletes += 1,
            DiffRowKind::Replace => stats.modifies += 1,
            DiffRowKind::Equal => {}
        }
    }
    let mut row_idx = 0usize;
    while row_idx < rows.len() {
        if rows[row_idx].kind == DiffRowKind::Equal {
            row_idx += 1;
            continue;
        }
        let start = row_idx;
        let mut has_insert = false;
        let mut has_delete = false;
        let mut has_replace = false;
        while row_idx < rows.len() && rows[row_idx].kind != DiffRowKind::Equal {
            match rows[row_idx].kind {
                DiffRowKind::Insert => has_insert = true,
                DiffRowKind::Delete => has_delete = true,
                DiffRowKind::Replace => has_replace = true,
                DiffRowKind::Equal => {}
            }
            row_idx += 1;
        }
        let kind = if has_replace {
            "replace"
        } else if has_insert && has_delete {
            "mixed"
        } else if has_insert {
            "insert"
        } else {
            "delete"
        };
        hunks.push(HunkRange {
            id: hunks.len() + 1,
            start_row: start,
            end_row: row_idx,
            kind: kind.to_string(),
        });
    }
    stats.hunks = hunks.len();

    CompareTextResult {
        rows,
        hunks,
        stats,
        left_lines: left_lines.len(),
        right_lines: right_lines.len(),
        fast_fallback,
    }
}

/* ============================ 3-Way Conflict ============================ */

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictBlock {
    pub id: usize,
    pub start_line: usize,
    pub end_line: usize,
    pub mine: Vec<String>,
    pub base: Vec<String>,
    pub theirs: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum ConflictPart {
    Text(Vec<String>),
    Block(ConflictBlock),
}

#[derive(Debug, Clone, Default)]
pub struct ParsedConflictFile {
    pub parts: Vec<ConflictPart>,
    pub blocks: Vec<ConflictBlock>,
    pub total_lines: usize,
    pub eol: String,
    pub had_trailing_newline: bool,
}

fn split_body(text: &str) -> (Vec<String>, String, bool) {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let normalized = text.replace("\r\n", "\n");
    let had_trailing = normalized.ends_with('\n');
    let body = normalized.strip_suffix('\n').unwrap_or(&normalized);
    let lines: Vec<String> = if normalized.is_empty() {
        Vec::new()
    } else {
        body.split('\n').map(|s| s.to_string()).collect()
    };
    (lines, eol.to_string(), had_trailing)
}

pub fn parse_conflict_file(text: &str) -> ParsedConflictFile {
    let (lines, eol, had_trailing) = split_body(text);
    let total_lines = lines.len();
    let mut parts: Vec<ConflictPart> = Vec::new();
    let mut blocks: Vec<ConflictBlock> = Vec::new();
    let mut text_buf: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        if lines[i].starts_with("<<<<<<<") {
            let start = i;
            let mut j = i + 1;
            let mut state = 1u8; // 1 mine, 2 base, 3 theirs
            let mut mine: Vec<String> = Vec::new();
            let mut base: Vec<String> = Vec::new();
            let mut theirs: Vec<String> = Vec::new();
            let mut end: Option<usize> = None;
            while j < lines.len() {
                let l = &lines[j];
                if l.starts_with("|||||||") && state == 1 {
                    state = 2;
                } else if l.starts_with("=======") && (state == 1 || state == 2) {
                    state = 3;
                } else if l.starts_with(">>>>>>>") && state == 3 {
                    end = Some(j);
                    break;
                } else {
                    match state {
                        1 => mine.push(l.clone()),
                        2 => base.push(l.clone()),
                        _ => theirs.push(l.clone()),
                    }
                }
                j += 1;
            }
            if let Some(end_line) = end {
                if !text_buf.is_empty() {
                    parts.push(ConflictPart::Text(std::mem::take(&mut text_buf)));
                }
                let id = blocks.len() + 1;
                let block = ConflictBlock {
                    id,
                    start_line: start + 1,
                    end_line: end_line + 1,
                    mine,
                    base,
                    theirs,
                };
                blocks.push(block.clone());
                parts.push(ConflictPart::Block(block));
                i = end_line + 1;
                continue;
            }
            // 不完整的冲突标记按普通文本处理，避免丢内容。
        }
        text_buf.push(lines[i].clone());
        i += 1;
    }
    if !text_buf.is_empty() {
        parts.push(ConflictPart::Text(text_buf));
    }
    ParsedConflictFile {
        parts,
        blocks,
        total_lines,
        eol,
        had_trailing_newline: had_trailing,
    }
}

pub fn split_blocks(text: &str) -> Vec<ConflictBlock> {
    parse_conflict_file(text).blocks
}

pub fn contains_conflict_markers(text: &str) -> bool {
    text.contains("<<<<<<<") && text.contains(">>>>>>>")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockResolutionInput {
    pub id: usize,
    /// mine | theirs | both | base | manual
    pub choice: String,
    pub manual_text: Option<String>,
    /// mine_first（默认） | theirs_first
    pub both_order: Option<String>,
}

fn manual_to_lines(s: &str) -> Vec<String> {
    let normalized = s.replace("\r\n", "\n");
    let body = normalized.strip_suffix('\n').unwrap_or(&normalized);
    if normalized.is_empty() {
        Vec::new()
    } else {
        body.split('\n').map(|l| l.to_string()).collect()
    }
}

/// 用逐块裁决结果拼接最终文件内容。未裁决的块会返回错误。
pub fn assemble_merged(
    text: &str,
    resolutions: &[BlockResolutionInput],
) -> Result<String, String> {
    let parsed = parse_conflict_file(text);
    let mut out_lines: Vec<String> = Vec::new();
    let mut missing = 0usize;
    for part in &parsed.parts {
        match part {
            ConflictPart::Text(lines) => out_lines.extend(lines.iter().cloned()),
            ConflictPart::Block(block) => {
                let Some(res) = resolutions.iter().find(|r| r.id == block.id) else {
                    missing += 1;
                    continue;
                };
                let choice = res.choice.to_ascii_lowercase();
                let chosen: Vec<String> = match choice.as_str() {
                    "mine" => block.mine.clone(),
                    "theirs" => block.theirs.clone(),
                    "base" => block.base.clone(),
                    "manual" => manual_to_lines(res.manual_text.as_deref().unwrap_or("")),
                    "both" => {
                        let mut v = Vec::new();
                        let theirs_first = res
                            .both_order
                            .as_deref()
                            .map(|o| o.eq_ignore_ascii_case("theirs_first"))
                            .unwrap_or(false);
                        if theirs_first {
                            v.extend(block.theirs.clone());
                            v.extend(block.mine.clone());
                        } else {
                            v.extend(block.mine.clone());
                            v.extend(block.theirs.clone());
                        }
                        v
                    }
                    other => {
                        return Err(format!("未知的冲突块处理方式：{other}"));
                    }
                };
                out_lines.extend(chosen);
            }
        }
    }
    if missing > 0 {
        return Err(format!("还有 {missing} 处冲突未裁决"));
    }
    let mut out = out_lines.join(&parsed.eol);
    if parsed.had_trailing_newline {
        out.push_str(&parsed.eol);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_basic_replace_and_insert() {
        let a = "line1\nline2\nline3\n";
        let b = "line1\nline2 changed\nline3\nline4\n";
        let res = compare_text(
            a,
            b,
            &CompareOptions {
                ignore_whitespace: false,
                ignore_case: false,
            },
        );
        assert_eq!(res.rows.len(), 4);
        assert_eq!(res.rows[0].kind, DiffRowKind::Equal);
        assert_eq!(res.rows[1].kind, DiffRowKind::Replace);
        assert_eq!(res.rows[2].kind, DiffRowKind::Equal);
        assert_eq!(res.rows[3].kind, DiffRowKind::Insert);
        assert_eq!(res.stats.modifies, 1);
        assert_eq!(res.stats.inserts, 1);
        assert_eq!(res.hunks.len(), 2);
        let segs = res.rows[1].right_segments.as_ref().unwrap();
        assert!(segs.iter().any(|s| s.changed && s.text.contains("changed")));
    }

    #[test]
    fn diff_delete_and_accept_options() {
        let a = "alpha\nbeta  \ngamma\n";
        let b = "alpha\nBETA\ngamma\n";
        let res = compare_text(
            a,
            b,
            &CompareOptions {
                ignore_whitespace: true,
                ignore_case: true,
            },
        );
        assert!(res.hunks.is_empty());
        assert_eq!(res.rows.len(), 3);
        let res2 = compare_text(a, "alpha\ngamma\n", &CompareOptions::default());
        assert_eq!(res2.stats.deletes, 1);
        assert_eq!(res2.rows[1].kind, DiffRowKind::Delete);
    }

    #[test]
    fn conflict_parse_assemble_choices() {
        let text = "top\na\n<<<<<<< .mine\nmine1\nmine2\n||||||| .r1\nbase1\n=======\ntheirs1\n>>>>>>> .r2\nz\n";
        let parsed = parse_conflict_file(text);
        assert_eq!(parsed.blocks.len(), 1);
        let b = &parsed.blocks[0];
        assert_eq!(b.mine, vec!["mine1", "mine2"]);
        assert_eq!(b.base, vec!["base1"]);
        assert_eq!(b.theirs, vec!["theirs1"]);

        let mine = assemble_merged(
            text,
            &[BlockResolutionInput {
                id: 1,
                choice: "mine".into(),
                manual_text: None,
                both_order: None,
            }],
        )
        .unwrap();
        assert_eq!(mine, "top\na\nmine1\nmine2\nz\n");

        let both = assemble_merged(
            text,
            &[BlockResolutionInput {
                id: 1,
                choice: "both".into(),
                manual_text: None,
                both_order: Some("theirs_first".into()),
            }],
        )
        .unwrap();
        assert_eq!(both, "top\na\ntheirs1\nmine1\nmine2\nz\n");
        assert!(assemble_merged(text, &[]).is_err());
    }
}