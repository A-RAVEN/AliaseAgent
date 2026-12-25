//! Pure decisions for one authorized projection. Ranges are half-open offsets
//! in the projection, never arithmetic on database sequence numbers.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::ops::Range;

const INVALID: &str = "invalid_compaction_arguments";
type Decision = Result<Value, &'static str>;

fn read<'a, T: Deserialize<'a>>(value: &'a Value) -> Result<T, &'static str> {
    T::deserialize(value).map_err(|_| INVALID)
}

pub(crate) fn decide(method: &str, args: &Value) -> Decision {
    match method {
        "plan.budget" => budget(read(args)?),
        "plan.wait" => {
            let window: i64 = read(&args["window"])?;
            let projected: i64 = read(&args["projected"])?;
            let bound = threshold(window, &args["percent"], WAIT_DEFAULT);
            Ok(json!({"wait": window > 0 && projected > bound,"threshold":bound}))
        }
        "plan.safe" => {
            let rows: Vec<Row> = read(&args["history"])?;
            let indexes: Vec<_> = (1..rows.len()).filter(|&i| rows[i].safe()).collect();
            Ok(json!({"indexes": indexes}))
        }
        "plan.l2" => l2(read(&args["entries"])?, read(&args["threshold"])?),
        "plan.bands" => {
            let p: Plan = read(args)?;
            let (level1, level2) = p.bands();
            Ok(json!({"threshold":p.threshold(), "level1":level1, "level2":level2}))
        }
        "plan.closed" => read::<Plan>(args)?.closed(),
        "plan.seam" => {
            let p: Plan = read(args)?;
            let (start, budget, _) = p.tail();
            let fold = Fold::new(&p.history[start..], budget, p.threshold());
            Ok(json!({"far":fold.choice(start)}))
        }
        "plan.tree" => read::<Plan>(args)?.tree(read(&args["generate"])?),
        _ => Err("unknown_compaction_method"),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Budget {
    context_window: i64,
    thinking_mode: String,
    system_units: u64,
    tool_units: u64,
    message_units: u64,
    image_count: u32,
    image_tokens_per_image: u32,
    measured_summary_adjustment: i64,
    effective_default_max_tokens: Option<i64>,
    catalog_max_output_tokens: Option<i64>,
}

fn budget(b: Budget) -> Decision {
    // Units describe the exact UTF-16 render, including escaped wrappers but
    // with image data replaced by a placeholder even inside tool results.
    // Plan space for a response, without reserving the entire catalog maximum.
    // The actual request is resolved after media and forecast adjustments.
    let estimate = ((i128::from(b.context_window.max(1)) + 19) / 20) as i64;
    let (reserve, source) = match (b.thinking_mode.as_str(), b.effective_default_max_tokens) {
        ("summary", Some(n)) if n > 0 => (n, "effectiveDefault"),
        _ => match b.catalog_max_output_tokens {
            Some(n) if n > 0 && n < estimate => (n, "catalogLimit"),
            _ => (estimate, "estimatedDefault"),
        },
    };
    let tokens = |units: u64| units.div_ceil(4) as i64;
    let system = tokens(b.system_units);
    let tools = tokens(b.tool_units);
    let messages = tokens(b.message_units)
        .max(1)
        .checked_add(b.measured_summary_adjustment)
        .ok_or(INVALID)?
        .max(1);
    let images = i64::from(b.image_count)
        .checked_mul(i64::from(b.image_tokens_per_image))
        .ok_or(INVALID)?;
    let input = [system, tools, messages, images]
        .into_iter()
        .try_fold(0i64, i64::checked_add)
        .ok_or(INVALID)?;
    let excess = i64::try_from(
        (i128::from(input) + i128::from(reserve) - i128::from(b.context_window)).max(0),
    )
    .map_err(|_| INVALID)?;
    Ok(json!({
        "systemTokens":system, "toolTokens":tools, "messageTokens":messages,
        "imageCount":b.image_count, "imageTokens":images,
        "reservedOutputTokens":reserve, "outputSource":source,
        "inputTokens":input, "excessTokens":excess, "fits":excess==0,
    }))
}

const BATCH_DEFAULT: i64 = 25;
const WAIT_DEFAULT: i64 = 75;
pub(crate) const PERCENT_FIELDS: [(&str, i64); 2] = [
    ("compaction_threshold_percent", BATCH_DEFAULT),
    ("compaction_wait_threshold_percent", WAIT_DEFAULT),
];
fn percent(value: &Value) -> Option<i64> {
    value.as_i64().filter(|n| (1..=100).contains(n))
}
// Resolve on the runtime copy only. Neither authoring nor diagnostics
// should change the user's stored settings.
pub(crate) fn resolve_percentages(template: &mut Value, mut invalid: impl FnMut(&'static str, i64)) {
    for (key, default) in PERCENT_FIELDS {
        let value = template.get(key);
        let valid = value.and_then(percent);
        if value.is_some() && valid.is_none() {
            invalid(key, default)
        }
        template[key] = json!(valid.unwrap_or(default));
    }
}
fn threshold(window: i64, value: &Value, default: i64) -> i64 {
    let p = percent(value).unwrap_or(default);
    (i128::from(window.max(0)) * i128::from(p) / 100) as i64
}

#[derive(Deserialize)]
struct Row {
    seq: Option<i64>,
    raw: u32,
    role: String,
    tools: bool,
}

impl Row {
    fn safe(&self) -> bool {
        self.role == "user" || (self.role == "assistant" && !self.tools)
    }
}

fn raw(rows: &[Row]) -> i64 {
    rows.iter().map(|r| i64::from(r.raw)).sum()
}

#[derive(Deserialize)]
struct Node {
    lo: i64,
    hi: i64,
    cost: u32,
    level: u32,
}

#[derive(Deserialize)]
struct Plan {
    history: Vec<Row>,
    window: i64,
    #[serde(default)]
    percent: Value,
    floor: Option<i64>,
    #[serde(default)]
    closed: Vec<Node>,
    #[serde(default)]
    stale: Vec<[i64; 2]>,
    #[serde(default)]
    rebuild: BTreeSet<i64>,
    #[serde(default)]
    proposals: Vec<Proposal>,
}

#[derive(Deserialize)]
struct Proposal {
    start: usize,
    cuts: Vec<i64>,
}

#[derive(Serialize)]
struct Segment {
    start: usize,
    end: usize,
    summary: bool,
    reuse: Option<usize>,
}

#[derive(Default, Serialize)]
struct Tree {
    segments: Vec<Segment>,
    choices: Vec<Choice>,
}

impl Tree {
    fn push(&mut self, range: Range<usize>, summary: bool, reuse: Option<usize>) {
        if !range.is_empty() {
            self.segments.push(Segment {
                start: range.start,
                end: range.end,
                summary,
                reuse,
            });
        }
    }
}

impl Plan {
    fn threshold(&self) -> i64 {
        threshold(self.window, &self.percent, BATCH_DEFAULT)
    }

    // Distance excludes the current row. L1 checks the oldest row of its
    // span, L2 the newest (the least distance anywhere in the entire span).
    fn bands(&self) -> (Vec<bool>, Vec<bool>) {
        let t = self.threshold();
        let mut near = vec![false; self.history.len()];
        let mut far = vec![false; self.history.len()];
        let mut newer = 0;
        for (i, row) in self.history.iter().enumerate().rev() {
            near[i] = newer > t;
            far[i] = newer > t.saturating_mul(2);
            newer += i64::from(row.raw);
        }
        (near, far)
    }

    fn covered_through(&self) -> i64 {
        self.closed.iter().map(|node| node.hi).max().unwrap_or(-1)
    }

    fn tail(&self) -> (usize, i64, i64) {
        let floor = self.floor.unwrap_or_else(|| self.covered_through());
        let start = self
            .history
            .iter()
            .position(|r| r.seq.unwrap_or(0) > floor)
            .unwrap_or(self.history.len());
        let frozen: i64 = self.closed.iter().map(|n| i64::from(n.cost)).sum();
        (start, self.window.saturating_sub(frozen).max(0), frozen)
    }

    fn closed(&self) -> Decision {
        let through = self.covered_through();
        let (_, far) = self.bands();
        let mut order: Vec<_> = self.closed.iter().enumerate().collect();
        order.sort_by_key(|(_, n)| (n.lo, Reverse(n.hi), Reverse(n.level)));
        let mut picked = vec![];
        let mut last = 0;
        let mut covered_by_l2 = -1;
        let mut projected = BTreeSet::new();
        let mut rebuild = BTreeSet::new();
        let span = |lo, hi| {
            let mut indexes = self
                .history
                .iter()
                .enumerate()
                .filter_map(|(i, r)| r.seq.filter(|s| (lo..=hi).contains(s)).map(|_| i));
            let first = indexes.next()?;
            Some(first..=indexes.next_back().unwrap_or(first))
        };
        for (index, n) in order {
            if n.lo <= last {
                continue;
            }
            let Some(range) = span(n.lo, n.hi) else {
                continue;
            };
            // Even when an L2 is still too close to substitute, its children
            // remain frozen. Keeping their L1 entries prevents a second fold.
            if n.level == 2 {
                covered_by_l2 = n.hi;
            }
            if n.level >= 2 && !far[*range.end()] {
                continue;
            }
            projected.extend(self.history[range].iter().filter_map(|r| r.seq));
            picked.push(json!({"index":index, "covered":n.hi<=covered_by_l2}));
            last = n.hi;
        }
        for &[lo, hi] in &self.stale {
            if lo > through {
                continue;
            }
            if let Some(range) = span(lo, hi) {
                rebuild.extend(
                    self.history[range]
                        .iter()
                        .filter_map(|r| r.seq)
                        .filter(|s| !projected.contains(s)),
                );
            }
        }
        Ok(json!({"picked":picked, "coveredThrough":through, "rebuild":rebuild}))
    }

    fn tree(&self, generate: bool) -> Decision {
        let (tail, budget, frozen) = self.tail();
        let mut tree = Tree::default();
        let mut cursor = 0;
        let mut projected = frozen + raw(&self.history[tail..]);
        for (index, n) in self.closed.iter().enumerate() {
            let covered = &self.history[cursor..tail];
            let Some(offset) = covered.iter().position(|row| row.seq.unwrap_or(0) >= n.lo) else {
                continue;
            };
            let start = cursor + offset;
            let count = covered[offset..]
                .iter()
                .take_while(|r| r.seq.unwrap_or(0) <= n.hi)
                .count();
            if count == 0 {
                continue;
            }
            projected += raw(&self.history[cursor..start]);
            self.gap(&mut tree, cursor..start, generate);
            cursor = start + count;
            tree.push(start..cursor, true, Some(index));
        }
        projected += raw(&self.history[cursor..tail]);
        self.gap(&mut tree, cursor..tail, generate);
        self.fold(&mut tree, tail..self.history.len(), budget, generate);
        Ok(json!({
            "shouldCompact":tree.segments.iter().any(|s| s.summary),
            "projectedTokens":projected, "segments":tree.segments, "choices":tree.choices,
        }))
    }

    fn gap(&self, tree: &mut Tree, gap: Range<usize>, generate: bool) {
        let rebuild = |r: &Row| r.seq.is_some_and(|s| self.rebuild.contains(&s));
        let mut start = gap.start;
        for run in self.history[gap].chunk_by(|a, b| rebuild(a) == rebuild(b)) {
            let end = start + run.len();
            if rebuild(&run[0]) {
                self.fold(tree, start..end, self.window, generate);
            } else {
                tree.push(start..end, false, None);
            }
            start = end;
        }
    }

    fn fold(&self, tree: &mut Tree, range: Range<usize>, budget: i64, generate: bool) {
        let rows = &self.history[range.clone()];
        let t = self.threshold();
        let fold = Fold::new(rows, budget, t);
        let mut cursor = range.start;
        if let Some(choice) = fold.choice(range.start) {
            let mut cuts = fold.cuts.as_slice();
            if generate && choice.k > 1 {
                if let Some(proposal) = self.proposals.iter().find(|p| p.start == range.start) {
                    if fold.accepts(&rows[..fold.end], t, &proposal.cuts) {
                        cuts = &proposal.cuts;
                    }
                }
                tree.choices.push(choice);
            }
            for &cut in cuts {
                let next = range.start + cut as usize;
                tree.push(cursor..next, generate, None);
                cursor = next;
            }
            tree.push(cursor..range.start + fold.end, generate, None);
            cursor = range.start + fold.end;
        }
        tree.push(cursor..range.end, false, None);
    }
}

#[derive(Serialize)]
struct Choice {
    start: usize,
    end: usize,
    k: usize,
}

struct Fold {
    end: usize,
    cuts: Vec<i64>,
}

impl Fold {
    fn new(rows: &[Row], budget: i64, t: i64) -> Self {
        // Determine all nominal crossings before snapping. Rendering an
        // assistant tool call also renders its result from the same row.
        let mut crossings = vec![];
        let mut acc = 0;
        for (i, row) in rows.iter().enumerate() {
            acc += i64::from(row.raw);
            if acc > t {
                crossings.push(i + 1);
                acc = 0;
            }
        }
        let mut end = crossings.pop().unwrap_or(0);
        if end == 0 && acc > budget {
            // The frozen prefix consumed the remaining capacity. Preserve
            // the largest fitting suffix, even if there is no complete batch.
            end = rows.len();
            let mut remaining = budget;
            while end > 0 && i64::from(rows[end - 1].raw) <= remaining {
                remaining -= i64::from(rows[end - 1].raw);
                end -= 1;
            }
        }
        if end > 0 {
            while end + 1 < rows.len() && !rows[end].safe() {
                end += 1;
            }
        }
        let mut cuts = vec![];
        let mut next = 0;
        for crossing in crossings {
            next = next.max(crossing);
            while next < end && !rows[next].safe() {
                next += 1;
            }
            if next < end && cuts.last() != Some(&(next as i64)) {
                cuts.push(next as i64);
            }
        }
        Self { end, cuts }
    }

    fn choice(&self, start: usize) -> Option<Choice> {
        (self.end > 0).then_some(Choice {
            start,
            end: start + self.end,
            k: self.cuts.len() + 1,
        })
    }

    // A suggestion can move interior cuts only. Reject the entire set if
    // any batch is too small, too far from its anchor or starts mid-round.
    fn accepts(&self, far: &[Row], t: i64, cuts: &[i64]) -> bool {
        if cuts.len() != self.cuts.len() {
            return false;
        }
        let width = (far.len() / (2 * (cuts.len() + 1))).max(1);
        let floor = (t / 2).max(1);
        let mut prev = 0;
        for (&cut, &anchor) in cuts.iter().zip(&self.cuts) {
            let Ok(cut) = usize::try_from(cut) else {
                return false;
            };
            if cut <= prev
                || cut >= far.len()
                || !far[cut].safe()
                || cut.abs_diff(anchor as usize) > width
                || raw(&far[prev..cut]) < floor
            {
                return false;
            }
            prev = cut;
        }
        raw(&far[prev..]) >= floor
    }
}

#[derive(Deserialize)]
struct Entry {
    level: u32,
    summary: bool,
    verbatim: bool,
    covered: bool,
    attempted: bool,
    oldest: Option<usize>,
    newest: Option<usize>,
    tokens: u32,
}

fn l2(entries: Vec<Entry>, threshold: i64) -> Decision {
    let mut start = 0;
    let mut sum = 0;
    let mut previous = None;
    for (i, e) in entries.iter().enumerate() {
        if !e.summary || e.level != 1 || e.verbatim || e.covered || e.attempted {
            previous = None;
            continue;
        }
        let (Some(oldest), Some(newest)) = (e.oldest, e.newest) else {
            previous = None;
            continue;
        };
        if newest < oldest {
            return Err(INVALID);
        }
        if previous != Some(oldest) {
            start = i;
            sum = 0;
        }
        previous = newest.checked_add(1);
        sum += i64::from(e.tokens);
        if sum > threshold {
            return Ok(json!({"group":{"start":start,"count":i-start+1}}));
        }
    }
    Ok(json!({"group":null}))
}

#[cfg(test)]
#[path = "compaction_plan_tests.rs"]
mod tests;
