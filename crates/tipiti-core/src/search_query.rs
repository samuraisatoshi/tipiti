// 3-layer block-pruned query engine over local and remote ArchiveReader sources.
use crate::format::{ArchiveReader, BlockRecord, decode_block};
use crate::search_index::SearchIndex;
use crate::search_tokenize::parse_iso8601_millis;
use std::collections::HashSet;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    fn eval(self, lhs: i64, rhs: i64) -> bool {
        match self {
            Self::Eq => lhs == rhs,
            Self::Ne => lhs != rhs,
            Self::Lt => lhs < rhs,
            Self::Le => lhs <= rhs,
            Self::Gt => lhs > rhs,
            Self::Ge => lhs >= rhs,
        }
    }

    fn overlaps_range(self, mn: i64, mx: i64, rhs: i64) -> bool {
        match self {
            Self::Eq => mn <= rhs && rhs <= mx,
            Self::Ne => !(mn == rhs && mx == rhs),
            Self::Lt => mn < rhs,
            Self::Le => mn <= rhs,
            Self::Gt => mx > rhs,
            Self::Ge => mx >= rhs,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryClause {
    Token(String),
    FieldEq { key: String, val: String },
    NumCmp { key: String, op: CmpOp, val: i64 },
}

#[derive(Debug, Clone, Default)]
pub struct SearchQuery {
    pub clauses: Vec<QueryClause>,
    pub since_ms: Option<i64>,
    pub until_ms: Option<i64>,
    pub entry_filter: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct PrunePlan {
    pub total_blocks: usize,
    pub indexed_blocks: usize,
    pub candidate_blocks: Vec<u32>,
    pub pruned_entry: usize,
    pub pruned_inverted: usize,
    pub pruned_zonemap: usize,
    pub pruned_bloom: usize,
}

#[derive(Debug, Clone)]
pub struct SearchMatch {
    pub entry: String,
    pub block_idx: u32,
    pub line: String,
}

#[derive(Debug, Clone, Default)]
pub struct SearchStats {
    pub used_index: bool,
    pub total_blocks: usize,
    pub indexed_blocks: usize,
    pub candidate_blocks: usize,
    pub blocks_decoded: usize,
    pub compressed_bytes_read: u64,
    pub raw_bytes_decoded: u64,
    pub pruned_entry: usize,
    pub pruned_inverted: usize,
    pub pruned_zonemap: usize,
    pub pruned_bloom: usize,
    pub total_matches: usize,
    pub elapsed_ms: u64,
}

pub struct SearchReport {
    pub matches: Vec<SearchMatch>,
    pub stats: SearchStats,
}

/// Parses CLI query expressions (`token`, `key=val`, `status>=500`, `latency_ms>200`).
pub fn parse_query_clauses(tokens: &[String]) -> Result<Vec<QueryClause>, String> {
    let mut clauses = Vec::new();
    for raw in tokens {
        let s = raw.trim();
        if s.is_empty() { continue; }
        let mut parsed = None;
        for (sym, op) in [
            (">=", CmpOp::Ge), ("<=", CmpOp::Le), ("!=", CmpOp::Ne),
            ("==", CmpOp::Eq), (">", CmpOp::Gt), ("<", CmpOp::Lt),
        ] {
            if let Some((k, v)) = s.split_once(sym)
                && !k.is_empty() && !v.is_empty()
            {
                if let Ok(num) = v.trim().parse::<i64>() {
                    parsed = Some(QueryClause::NumCmp {
                        key: k.trim().to_ascii_lowercase(),
                        op,
                        val: num,
                    });
                    break;
                } else if op == CmpOp::Eq {
                    parsed = Some(QueryClause::FieldEq {
                        key: k.trim().to_ascii_lowercase(),
                        val: v.trim().to_ascii_lowercase(),
                    });
                    break;
                }
            }
        }
        if let Some(c) = parsed {
            clauses.push(c);
        } else if let Some((k, v)) = s.split_once('=') {
            if !k.is_empty() && !v.is_empty() {
                clauses.push(QueryClause::FieldEq {
                    key: k.trim().to_ascii_lowercase(),
                    val: v.trim().to_ascii_lowercase(),
                });
            } else {
                clauses.push(QueryClause::Token(s.to_ascii_lowercase()));
            }
        } else {
            clauses.push(QueryClause::Token(s.to_ascii_lowercase()));
        }
    }
    Ok(clauses)
}

/// Applies Layer 1 (entry + inverted), Layer 2 (zone maps), and Layer 3 (Bloom) pruning.
pub fn prune_blocks(index: &SearchIndex, reader: &ArchiveReader, query: &SearchQuery) -> PrunePlan {
    let mut plan = PrunePlan {
        total_blocks: reader.blocks.len(),
        indexed_blocks: index.blocks.len(),
        ..Default::default()
    };
    let mut inv_sets: Vec<HashSet<u32>> = Vec::new();
    for c in &query.clauses {
        if let QueryClause::FieldEq { key, val } = c
            && index.exhaustive_keys.contains(key)
        {
            let term = format!("{key}={val}");
            let set: HashSet<u32> = index
                .inverted
                .get(&term)
                .map(|v| v.iter().copied().collect())
                .unwrap_or_default();
            inv_sets.push(set);
        }
    }
    for meta in &index.blocks {
        if let Some(ref ef) = query.entry_filter {
            let entry_name = reader.entries.get(meta.entry_idx as usize).map(|e| e.path.as_str()).unwrap_or("");
            if !entry_name.contains(ef.as_str()) {
                plan.pruned_entry += 1;
                continue;
            }
        }
        if inv_sets.iter().any(|set| !set.contains(&meta.block_idx)) {
            plan.pruned_inverted += 1;
            continue;
        }
        if query.since_ms.is_some() || query.until_ms.is_some() {
            match meta.ts_range {
                Some((mn, mx)) => {
                    if let Some(since) = query.since_ms && mx < since {
                        plan.pruned_zonemap += 1; continue;
                    }
                    if let Some(until) = query.until_ms && mn > until {
                        plan.pruned_zonemap += 1; continue;
                    }
                }
                None => { plan.pruned_zonemap += 1; continue; }
            }
        }
        let mut zone_reject = false;
        for c in &query.clauses {
            if let QueryClause::NumCmp { key, op, val } = c {
                let Some(&fid) = index.field_ids.get(key) else { zone_reject = true; break; };
                let Some(&(_, mn, mx)) = meta.zones.iter().find(|z| z.0 == fid) else {
                    zone_reject = true;
                    break;
                };
                if !op.overlaps_range(mn, mx, *val) {
                    zone_reject = true;
                    break;
                }
            }
        }
        if zone_reject { plan.pruned_zonemap += 1; continue; }

        let mut bloom_reject = false;
        for c in &query.clauses {
            match c {
                QueryClause::Token(tok) => {
                    if tok.len() >= 2 && tok.len() <= 96 && !meta.bloom.may_contain(tok.as_bytes()) {
                        bloom_reject = true;
                        break;
                    }
                }
                QueryClause::FieldEq { key, val } => {
                    let kv = format!("{key}={val}");
                    let alt_level = key == "level" && meta.bloom.may_contain(val.as_bytes());
                    if !meta.bloom.may_contain(kv.as_bytes()) && !alt_level {
                        bloom_reject = true;
                        break;
                    }
                }
                QueryClause::NumCmp { .. } => {}
            }
        }
        if bloom_reject { plan.pruned_bloom += 1; continue; }
        plan.candidate_blocks.push(meta.block_idx);
    }
    plan
}

fn line_extract_ts_ms(line: &str) -> Option<i64> {
    if line.len() >= 19 {
        for cand in [line.get(..24), line.get(..19)].into_iter().flatten() {
            if let Some(ms) = parse_iso8601_millis(cand) { return Some(ms); }
        }
    }
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i + 19 <= bytes.len() {
        if bytes[i] == b'2' && bytes[i + 4] == b'-' && bytes[i + 7] == b'-'
            && matches!(bytes[i + 10], b'T' | b't' | b' ')
        {
            let end = (i + 32).min(bytes.len());
            let mut j = i + 19;
            while j < end && !matches!(bytes[j], b'"' | b'\'' | b' ' | b',' | b')' | b']') { j += 1; }
            if let Some(ms) = parse_iso8601_millis(&line[i..j]) { return Some(ms); }
        }
        i += 1;
    }
    None
}

fn extract_field_value<'a>(line: &'a str, key_lower: &str) -> Option<&'a str> {
    let lower = line.to_ascii_lowercase();
    let json_pat = format!("\"{key_lower}\"");
    if let Some(pos) = lower.find(&json_pat) {
        let rest = line[pos + json_pat.len()..].trim_start();
        if let Some(after_colon) = rest.strip_prefix(':') {
            let v = after_colon.trim_start();
            if let Some(s) = v.strip_prefix('"') {
                let end = s.find('"').unwrap_or(s.len());
                return Some(&s[..end]);
            }
            let end = v.find([',', '}', ']', ' ', '\t']).unwrap_or(v.len());
            return Some(&v[..end]);
        }
    }
    let kv_pat = format!("{key_lower}=");
    if let Some(pos) = lower.find(&kv_pat) {
        let valid_boundary = pos == 0 || !lower.as_bytes()[pos - 1].is_ascii_alphanumeric();
        if valid_boundary {
            let v = &line[pos + kv_pat.len()..];
            let v = v.strip_prefix('"').or_else(|| v.strip_prefix('\'')).unwrap_or(v);
            let end = v.find(['"', '\'', ',', ';', ' ', '\t']).unwrap_or(v.len());
            return Some(&v[..end]);
        }
    }
    None
}

fn line_matches_query(line: &str, query: &SearchQuery) -> bool {
    let lower = line.to_ascii_lowercase();
    if query.since_ms.is_some() || query.until_ms.is_some() {
        let Some(ms) = line_extract_ts_ms(line) else { return false };
        if let Some(since) = query.since_ms && ms < since { return false; }
        if let Some(until) = query.until_ms && ms > until { return false; }
    }
    for c in &query.clauses {
        match c {
            QueryClause::Token(tok) => {
                if !lower.contains(tok.as_str()) { return false; }
            }
            QueryClause::FieldEq { key, val } => {
                if key == "sql:table" {
                    let up = line.to_ascii_uppercase();
                    let val_up = val.to_ascii_uppercase();
                    let hit = up.contains(&format!("INSERT INTO {val_up}"))
                        || up.contains(&format!("CREATE TABLE {val_up}"))
                        || up.contains(&format!("CREATE TABLE IF NOT EXISTS {val_up}"))
                        || up.contains(&format!("COPY {val_up}"));
                    if !hit { return false; }
                } else if key == "level" {
                    let fv = extract_field_value(line, "level").map(|s| s.to_ascii_lowercase());
                    if fv.as_deref() != Some(val.as_str()) && !lower.contains(&format!(" {val} ")) {
                        return false;
                    }
                } else if let Some(fv) = extract_field_value(line, key) {
                    if !fv.eq_ignore_ascii_case(val) { return false; }
                } else {
                    return false;
                }
            }
            QueryClause::NumCmp { key, op, val } => {
                let Some(fv) = extract_field_value(line, key) else { return false };
                let Ok(num) = fv.parse::<i64>() else { return false };
                if !op.eval(num, *val) { return false; }
            }
        }
    }
    true
}

/// Executes a query using the sidecar index when provided, or full scan otherwise.
#[derive(Debug, Clone, Copy)]
pub struct SearchExecOptions {
    pub threads: usize,
    pub memory_limit: u64,
}

impl Default for SearchExecOptions {
    fn default() -> Self {
        Self { threads: 1, memory_limit: 64 * 1024 * 1024 }
    }
}

fn decode_and_match_block(
    bidx: u32,
    entry: &str,
    rec: &BlockRecord,
    payload: &[u8],
    query: &SearchQuery,
) -> (u64, bool, u64, Vec<SearchMatch>) {
    let comp = payload.len() as u64;
    let Ok(plain) = decode_block(rec, payload) else {
        return (comp, false, 0, Vec::new());
    };
    let raw = plain.len() as u64;
    let mut hits = Vec::new();
    if let Ok(text) = std::str::from_utf8(&plain) {
        for line in text.lines() {
            if line_matches_query(line, query) {
                hits.push(SearchMatch { entry: entry.to_string(), block_idx: bidx, line: line.to_string() });
            }
        }
    }
    (comp, true, raw, hits)
}

/// Executes a query using the sidecar index when provided, or full scan otherwise.
pub fn execute_search(
    reader: &ArchiveReader,
    index: Option<&SearchIndex>,
    query: &SearchQuery,
) -> Result<SearchReport, String> {
    execute_search_with_options(reader, index, query, SearchExecOptions::default())
}

/// Executes a query with bounded in-flight memory and deterministic parallel block decoding.
pub fn execute_search_with_options(
    reader: &ArchiveReader,
    index: Option<&SearchIndex>,
    query: &SearchQuery,
    opts: SearchExecOptions,
) -> Result<SearchReport, String> {
    let t0 = Instant::now();
    let eff_threads = opts.threads.max(1);
    let mem_limit = opts.memory_limit.max(1024 * 1024);
    let mut stats = SearchStats {
        used_index: index.is_some(),
        total_blocks: reader.blocks.len(),
        ..Default::default()
    };
    let targets: Vec<(u32, String, BlockRecord)> = if let Some(idx) = index {
        let plan = prune_blocks(idx, reader, query);
        stats.indexed_blocks = plan.indexed_blocks;
        stats.pruned_entry = plan.pruned_entry;
        stats.pruned_inverted = plan.pruned_inverted;
        stats.pruned_zonemap = plan.pruned_zonemap;
        stats.pruned_bloom = plan.pruned_bloom;
        let mut out = Vec::with_capacity(plan.candidate_blocks.len());
        for bidx in plan.candidate_blocks {
            if let Some(&pos) = idx.block_pos.get(&bidx) {
                let eidx = idx.blocks[pos].entry_idx as usize;
                if let (Some(entry), Some(rec)) = (reader.entries.get(eidx), reader.blocks.get(bidx as usize)) {
                    out.push((bidx, entry.path.clone(), rec.clone()));
                }
            }
        }
        out
    } else {
        let mut out = Vec::new();
        for entry in &reader.entries {
            if let Some(ref ef) = query.entry_filter
                && !entry.path.contains(ef.as_str()) { continue; }
            let start = entry.first_block_idx as usize;
            let end = start.checked_add(entry.block_count as usize).ok_or("entry block overflow")?;
            if let Some(recs) = reader.blocks.get(start..end) {
                for (i, rec) in recs.iter().enumerate() {
                    out.push(((start + i) as u32, entry.path.clone(), rec.clone()));
                }
            }
        }
        out
    };
    stats.candidate_blocks = targets.len();
    let max_batch_blocks = (eff_threads * 4).max(16);
    let mut matches = Vec::new();
    let mut pos = 0usize;
    'outer: while pos < targets.len() {
        let mut end = pos;
        let mut batch_raw = 0u64;
        while end < targets.len() && (end - pos) < max_batch_blocks {
            let need = (targets[end].2.raw_len as u64).saturating_add(targets[end].2.comp_len as u64);
            if end > pos && batch_raw.saturating_add(need) > mem_limit { break; }
            batch_raw = batch_raw.saturating_add(need);
            end += 1;
        }
        let chunk = &targets[pos..end];
        let recs: Vec<BlockRecord> = chunk.iter().map(|(_, _, r)| r.clone()).collect();
        let payloads = reader.read_raw_blocks_batch(&recs)?;
        let results: Vec<(u64, bool, u64, Vec<SearchMatch>)> = if eff_threads > 1 && chunk.len() > 1 {
            let workers = eff_threads.min(chunk.len());
            let per = chunk.len().div_ceil(workers);
            std::thread::scope(|s| {
                let mut handles = Vec::with_capacity(workers);
                for wi in 0..workers {
                    let lo = wi * per;
                    if lo >= chunk.len() { break; }
                    let hi = (lo + per).min(chunk.len());
                    let c_slice = &chunk[lo..hi];
                    let p_slice = &payloads[lo..hi];
                    handles.push(s.spawn(move || {
                        c_slice.iter().zip(p_slice.iter())
                            .map(|((bidx, entry, rec), p)| decode_and_match_block(*bidx, entry, rec, p, query))
                            .collect::<Vec<_>>()
                    }));
                }
                let mut flat = Vec::with_capacity(chunk.len());
                for h in handles {
                    if let Ok(part) = h.join() { flat.extend(part); }
                }
                flat
            })
        } else {
            chunk.iter().zip(payloads.iter())
                .map(|((bidx, entry, rec), p)| decode_and_match_block(*bidx, entry, rec, p, query))
                .collect()
        };
        for (comp, ok, raw, hits) in results {
            stats.compressed_bytes_read += comp;
            if ok { stats.blocks_decoded += 1; stats.raw_bytes_decoded += raw; }
            for m in hits {
                stats.total_matches += 1;
                matches.push(m);
                if let Some(lim) = query.limit && matches.len() >= lim { break 'outer; }
            }
        }
        pos = end;
    }
    stats.elapsed_ms = t0.elapsed().as_millis() as u64;
    Ok(SearchReport { matches, stats })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mixed_query_clauses() {
        let q = parse_query_clauses(&[
            "trace-99".into(), "level=error".into(), "status>=500".into(), "@type=OrderEvent".into(),
        ]).unwrap();
        assert_eq!(q.len(), 4);
        assert_eq!(q[0], QueryClause::Token("trace-99".into()));
        assert_eq!(q[1], QueryClause::FieldEq { key: "level".into(), val: "error".into() });
        assert_eq!(q[2], QueryClause::NumCmp { key: "status".into(), op: CmpOp::Ge, val: 500 });
        assert_eq!(q[3], QueryClause::FieldEq { key: "@type".into(), val: "orderevent".into() });
    }
}

