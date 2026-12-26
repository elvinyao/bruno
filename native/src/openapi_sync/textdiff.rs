//! The Spec Diff modal's side-by-side text diff: the line diff jsdiff's
//! `createTwoFilesPatch` makes with the whole file as context, laid out as
//! Diff2Html and buildRows.js do (a deletion run beside the insertion run
//! after it, change blocks for Previous / Next).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ctx,
    Del,
    Ins,
    Empty,
    Hunk,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub left_num: Option<usize>,
    pub left: String,
    pub left_kind: Kind,
    pub right_num: Option<usize>,
    pub right: String,
    pub right_kind: Kind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextDiff {
    pub rows: Vec<Row>,
    /// Index ranges (inclusive) of consecutive changed rows.
    pub blocks: Vec<(usize, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Same,
    Del,
    Ins,
}

/// The edit-distance budget of the line diff; beyond it every line
/// counts as changed.
const MAX_EDITS: usize = 2_000;

/// Myers' diff of two line lists.
fn myers(a: &[&str], b: &[&str]) -> Vec<Op> {
    let (n, m) = (a.len(), b.len());
    let max = n + m;
    if max == 0 {
        return vec![];
    }
    let limit = max.min(MAX_EDITS);
    let offset = max as isize;
    let mut v = vec![0usize; 2 * max + 1];
    let mut trace: Vec<Vec<usize>> = Vec::new();
    let mut found = None;
    for d in 0..=limit as isize {
        let lo = (offset - d) as usize;
        let hi = (offset + d) as usize;
        trace.push(v[lo..=hi].to_vec());
        let mut k = -d;
        while k <= d {
            let i = (offset + k) as usize;
            let mut x = if k == -d || (k != d && v[i - 1] < v[i + 1]) {
                v[i + 1]
            } else {
                v[i - 1] + 1
            };
            let mut y = (x as isize - k) as usize;
            while x < n && y < m && a[x] == b[y] {
                x += 1;
                y += 1;
            }
            v[i] = x;
            if x >= n && y >= m {
                found = Some(d);
                break;
            }
            k += 2;
        }
        if found.is_some() {
            break;
        }
    }
    let Some(dmax) = found else {
        let mut ops = vec![Op::Del; n];
        ops.extend(std::iter::repeat_n(Op::Ins, m));
        return ops;
    };
    // Walk back through the saved frontiers.
    let mut ops = Vec::new();
    let (mut x, mut y) = (n as isize, m as isize);
    for d in (1..=dmax).rev() {
        let frontier = &trace[d as usize];
        let at = |k: isize| frontier[(k + d) as usize] as isize;
        let k = x - y;
        let prev_k = if k == -d || (k != d && at(k - 1) < at(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = at(prev_k);
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            ops.push(Op::Same);
            x -= 1;
            y -= 1;
        }
        if x == prev_x {
            ops.push(Op::Ins);
        } else {
            ops.push(Op::Del);
        }
        x = prev_x;
        y = prev_y;
    }
    while x > 0 && y > 0 {
        ops.push(Op::Same);
        x -= 1;
        y -= 1;
    }
    ops.reverse();
    ops
}

fn lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return vec![];
    }
    let text = text.strip_suffix('\n').unwrap_or(text);
    text.split('\n').collect()
}

impl TextDiff {
    pub fn new(old: &str, new: &str) -> Self {
        let (a, b) = (lines(old), lines(new));
        let ops = myers(&a, &b);
        let mut out = Self::default();
        if ops.iter().all(|o| *o == Op::Same) {
            return out;
        }
        let header = format!(
            "@@ -{},{} +{},{} @@",
            usize::from(!a.is_empty()),
            a.len(),
            usize::from(!b.is_empty()),
            b.len()
        );
        out.rows.push(Row {
            left_num: None,
            left: header.clone(),
            left_kind: Kind::Hunk,
            right_num: None,
            right: header,
            right_kind: Kind::Hunk,
        });
        let (mut i, mut j, mut k) = (0, 0, 0);
        while k < ops.len() {
            if ops[k] == Op::Same {
                out.rows.push(Row {
                    left_num: Some(i + 1),
                    left: a[i].to_owned(),
                    left_kind: Kind::Ctx,
                    right_num: Some(j + 1),
                    right: b[j].to_owned(),
                    right_kind: Kind::Ctx,
                });
                i += 1;
                j += 1;
                k += 1;
                continue;
            }
            let mut dels = vec![];
            while k < ops.len() && ops[k] == Op::Del {
                dels.push(i);
                i += 1;
                k += 1;
            }
            let mut inss = vec![];
            while k < ops.len() && ops[k] == Op::Ins {
                inss.push(j);
                j += 1;
                k += 1;
            }
            for p in 0..dels.len().max(inss.len()) {
                let (l, r) = (dels.get(p), inss.get(p));
                out.rows.push(Row {
                    left_num: l.map(|x| x + 1),
                    left: l.map(|x| a[*x].to_owned()).unwrap_or_default(),
                    left_kind: if l.is_some() { Kind::Del } else { Kind::Empty },
                    right_num: r.map(|x| x + 1),
                    right: r.map(|x| b[*x].to_owned()).unwrap_or_default(),
                    right_kind: if r.is_some() { Kind::Ins } else { Kind::Empty },
                });
            }
        }
        let mut current: Option<usize> = None;
        for (idx, row) in out.rows.iter().enumerate() {
            let changed = row.left_kind == Kind::Del || row.right_kind == Kind::Ins;
            if row.left_kind == Kind::Hunk || !changed {
                current = None;
                continue;
            }
            match current {
                Some(b) => out.blocks[b].1 = idx,
                None => {
                    out.blocks.push((idx, idx));
                    current = Some(out.blocks.len() - 1);
                }
            }
        }
        out
    }
}

/// `wrapIndex`: Previous from the first change goes to the last.
pub fn wrap(index: isize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    index.rem_euclid(len as isize) as usize
}
