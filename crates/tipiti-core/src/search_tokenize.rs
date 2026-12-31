// Pure-std tokenizer for NDJSON/JSON-LD, cloud logs, SQL text dumps, and plain text.
use crate::router::{self, ContentKind};
use std::collections::{HashMap, HashSet};

const MAX_TERM_LEN: usize = 96;
const MAX_FIELD_EQ_LEN: usize = 96;
const MAX_BLOOM_TOKENS_PER_BLOCK: usize = 250_000;
const MAX_INV_TERMS_PER_BLOCK: usize = 8_192;
const MAX_KEY_CARD_PER_BLOCK: usize = 64;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum IndexDocKind {
    Ndjson = 1,
    Log = 2,
    SqlText = 3,
    Text = 4,
}

impl IndexDocKind {
    pub fn from_u8(v: u8) -> Result<Self, String> {
        match v {
            1 => Ok(Self::Ndjson),
            2 => Ok(Self::Log),
            3 => Ok(Self::SqlText),
            4 => Ok(Self::Text),
            other => Err(format!("invalid index doc kind {other}")),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ndjson => "ndjson",
            Self::Log => "log",
            Self::SqlText => "sql",
            Self::Text => "text",
        }
    }
}

pub struct BlockTokens {
    pub doc_kind: IndexDocKind,
    pub inv_terms: HashSet<String>,
    pub inv_overflow_keys: HashSet<String>,
    pub inv_overflowed_all: bool,
    pub bloom_tokens: HashSet<String>,
    pub bloom_overflowed: bool,
    pub ts_min_ms: Option<i64>,
    pub ts_max_ms: Option<i64>,
    pub numeric_zones: HashMap<String, (i64, i64)>,
    inv_key_counts: HashMap<String, usize>,
}

impl BlockTokens {
    fn new(doc_kind: IndexDocKind) -> Self {
        Self {
            doc_kind,
            inv_terms: HashSet::new(),
            inv_overflow_keys: HashSet::new(),
            inv_overflowed_all: false,
            bloom_tokens: HashSet::new(),
            bloom_overflowed: false,
            ts_min_ms: None,
            ts_max_ms: None,
            numeric_zones: HashMap::new(),
            inv_key_counts: HashMap::new(),
        }
    }

    fn record_ts(&mut self, ms: i64) {
        self.ts_min_ms = Some(self.ts_min_ms.map_or(ms, |v| v.min(ms)));
        self.ts_max_ms = Some(self.ts_max_ms.map_or(ms, |v| v.max(ms)));
    }

    fn record_num(&mut self, key: &str, val: i64) {
        if key.is_empty() || key.len() > 40 { return; }
        let k = key.to_ascii_lowercase();
        let entry = self.numeric_zones.entry(k).or_insert((val, val));
        entry.0 = entry.0.min(val);
        entry.1 = entry.1.max(val);
    }

    fn add_bloom(&mut self, tok: &str) {
        if tok.is_empty() { return; }
        if self.bloom_tokens.len() >= MAX_BLOOM_TOKENS_PER_BLOCK {
            self.bloom_overflowed = true;
            return;
        }
        if tok.len() <= MAX_TERM_LEN {
            self.bloom_tokens.insert(tok.to_ascii_lowercase());
        }
    }

    fn add_inv(&mut self, term: String) {
        if self.inv_overflowed_all || term.is_empty() || term.len() > MAX_FIELD_EQ_LEN { return; }
        if self.inv_terms.contains(&term) { return; }
        if self.inv_terms.len() >= MAX_INV_TERMS_PER_BLOCK {
            self.inv_overflowed_all = true;
            return;
        }
        self.inv_terms.insert(term);
    }

    fn add_field_eq(&mut self, key: &str, val: &str) {
        let kl = key.to_ascii_lowercase();
        let vl = val.to_ascii_lowercase();
        if kl.is_empty() || vl.is_empty() || kl.len() > 40 || vl.len() > 56 { return; }
        let kv = format!("{kl}={vl}");
        self.add_bloom(&kv);
        if self.inv_overflow_keys.contains(&kl) || self.inv_overflowed_all { return; }
        if self.inv_terms.contains(&kv) { return; }
        let cnt = self.inv_key_counts.entry(kl.clone()).or_insert(0);
        *cnt += 1;
        if *cnt > MAX_KEY_CARD_PER_BLOCK {
            self.inv_overflow_keys.insert(kl);
            return;
        }
        self.add_inv(kv);
    }
    fn add_free_tokens(&mut self, s: &str) {
        let mut start = None;
        for (i, b) in s.bytes().enumerate() {
            let keep = b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':' | b'@');
            if keep && start.is_none() { start = Some(i); }
            else if !keep && let Some(st) = start.take() {
                let tok = &s[st..i];
                if tok.len() >= 2 && tok.len() <= MAX_TERM_LEN {
                    self.add_bloom(tok);
                }
                if tok.contains('-') || tok.contains(':') || tok.contains('.') {
                    for sub in tok.split(['-', ':', '.']) {
                        if sub.len() >= 4 && sub.len() <= MAX_TERM_LEN {
                            self.add_bloom(sub);
                        }
                    }
                }
            }
        }
        if let Some(st) = start {
            let tok = &s[st..];
            if tok.len() >= 2 && tok.len() <= MAX_TERM_LEN {
                self.add_bloom(tok);
            }
            if tok.contains('-') || tok.contains(':') || tok.contains('.') {
                for sub in tok.split(['-', ':', '.']) {
                    if sub.len() >= 4 && sub.len() <= MAX_TERM_LEN {
                        self.add_bloom(sub);
                    }
                }
            }
        }
    }
}
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = i64::from(m) + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parses ISO-8601 timestamps (`YYYY-MM-DD[T ]HH:MM:SS[.fff][Z|+00:00]`) into UTC epoch ms.
pub fn parse_iso8601_millis(s: &str) -> Option<i64> {
    let b = s.trim().as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') {
        return None;
    }
    if b[13] != b':' || b[16] != b':' { return None; }
    let yr: i64 = std::str::from_utf8(&b[0..4]).ok()?.parse().ok()?;
    let mo: u32 = std::str::from_utf8(&b[5..7]).ok()?.parse().ok()?;
    let dy: u32 = std::str::from_utf8(&b[8..10]).ok()?.parse().ok()?;
    let hr: i64 = std::str::from_utf8(&b[11..13]).ok()?.parse().ok()?;
    let mn: i64 = std::str::from_utf8(&b[14..16]).ok()?.parse().ok()?;
    let sc: i64 = std::str::from_utf8(&b[17..19]).ok()?.parse().ok()?;
    if !(1..=12).contains(&mo) || !(1..=31).contains(&dy) || hr > 23 || mn > 59 || sc > 60 {
        return None;
    }
    let mut pos = 19usize;
    let mut ms = 0i64;
    if pos < b.len() && b[pos] == b'.' {
        pos += 1;
        let mut scale = 100i64;
        while pos < b.len() && b[pos].is_ascii_digit() {
            if scale > 0 { ms += i64::from(b[pos] - b'0') * scale; scale /= 10; }
            pos += 1;
        }
    }
    let mut tz_off_ms = 0i64;
    if pos < b.len() && matches!(b[pos], b'+' | b'-') && pos + 6 <= b.len() && b[pos + 3] == b':' {
        let sign = if b[pos] == b'-' { -1i64 } else { 1i64 };
        let th: i64 = std::str::from_utf8(&b[pos + 1..pos + 3]).ok()?.parse().ok()?;
        let tm: i64 = std::str::from_utf8(&b[pos + 4..pos + 6]).ok()?.parse().ok()?;
        tz_off_ms = sign * (th * 3600 + tm * 60) * 1000;
    }
    let days = days_from_civil(yr, mo, dy);
    let secs = days * 86_400 + hr * 3_600 + mn * 60 + sc;
    Some(secs * 1000 + ms - tz_off_ms)
}

fn looks_like_sql_text(data: &[u8]) -> bool {
    let head = &data[..data.len().min(4096)];
    let Ok(s) = std::str::from_utf8(head) else { return false };
    let u = s.to_ascii_uppercase();
    u.contains("INSERT INTO ") || u.contains("CREATE TABLE ") || u.contains("COPY ")
        || u.contains("POSTGRESQL") || u.contains("MYSQLDUMP")
}

/// Detects whether a block belongs to an indexable text/structured format.
pub fn detect_index_doc_kind(path: &str, data: &[u8]) -> Option<IndexDocKind> {
    if data.is_empty() { return None; }
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".ndjson") || lower.ends_with(".jsonl") || lower.ends_with(".jsonld") {
        return Some(IndexDocKind::Ndjson);
    }
    if lower.ends_with(".sql") { return Some(IndexDocKind::SqlText); }
    if lower.ends_with(".log") { return Some(IndexDocKind::Log); }
    let kind = router::classify(path, data);
    match kind {
        ContentKind::StructuredNdjson => Some(IndexDocKind::Ndjson),
        ContentKind::CloudLog => Some(IndexDocKind::Log),
        ContentKind::TextOrCode => {
            if looks_like_sql_text(data) { Some(IndexDocKind::SqlText) }
            else { Some(IndexDocKind::Text) }
        }
        _ => {
            let probe = &data[..data.len().min(4096)];
            if !probe.contains(&0) && std::str::from_utf8(probe).is_ok() {
                if looks_like_sql_text(probe) { Some(IndexDocKind::SqlText) }
                else if lower.ends_with(".log") { Some(IndexDocKind::Log) }
                else if lower.ends_with(".json") { Some(IndexDocKind::Ndjson) }
                else { Some(IndexDocKind::Text) }
            } else {
                None
            }
        }
    }
}

fn scan_json_string(bytes: &[u8], start: usize) -> Option<(usize, usize)> {
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Some((start, i)),
            _ => i += 1,
        }
    }
    None
}

fn tokenize_json_line(line: &str, out: &mut BlockTokens) {
    let b = line.as_bytes();
    let mut i = 0usize;
    let mut last_key: Option<String> = None;
    let mut expect_val = false;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let Some((s, e)) = scan_json_string(b, i + 1) else { break };
                let text = &line[s..e];
                i = e + 1;
                let mut j = i;
                while j < b.len() && b[j].is_ascii_whitespace() { j += 1; }
                if j < b.len() && b[j] == b':' {
                    let k = text.to_ascii_lowercase();
                    out.add_inv(format!("k:{k}"));
                    out.add_bloom(text);
                    last_key = Some(k);
                    expect_val = true;
                    i = j + 1;
                } else {
                    if let Some(ms) = parse_iso8601_millis(text) {
                        out.record_ts(ms);
                    }
                    if expect_val {
                        if let Some(ref k) = last_key {
                            out.add_field_eq(k, text);
                        }
                        expect_val = false;
                    }
                    out.add_free_tokens(text);
                }
            }
            b'-' | b'0'..=b'9' if expect_val => {
                let st = i;
                if b[i] == b'-' { i += 1; }
                while i < b.len() && b[i].is_ascii_digit() { i += 1; }
                let num_s = &line[st..i];
                if let Ok(v) = num_s.parse::<i64>()
                    && let Some(ref k) = last_key
                {
                    out.record_num(k, v);
                    out.add_field_eq(k, num_s);
                }
                while i < b.len() && (b[i].is_ascii_digit() || matches!(b[i], b'.' | b'e' | b'E' | b'+' | b'-')) {
                    i += 1;
                }
                expect_val = false;
            }
            b'{' | b'}' | b'[' | b']' | b',' => { expect_val = false; i += 1; }
            _ => i += 1,
        }
    }
}

fn tokenize_log_line(line: &str, out: &mut BlockTokens) {
    if line.len() >= 19 {
        for cand in [line.get(..24), line.get(..19)].into_iter().flatten() {
            if let Some(ms) = parse_iso8601_millis(cand) {
                out.record_ts(ms);
                break;
            }
        }
    }
    for part in line.split_whitespace() {
        let p = part.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')' | '[' | ']' | '"'));
        if p.is_empty() { continue; }
        let up = p.to_ascii_uppercase();
        if matches!(up.as_str(), "TRACE" | "DEBUG" | "INFO" | "WARN" | "WARNING" | "ERROR" | "FATAL" | "CRITICAL") {
            out.add_field_eq("level", &up);
        }
        if let Some((k, v)) = p.split_once('=') {
            let v_clean = v.trim_matches(|c: char| matches!(c, '"' | '\'' | ','));
            out.add_free_tokens(v_clean);
            if !k.is_empty() && !v_clean.is_empty() {
                out.add_field_eq(k, v_clean);
                if let Ok(num) = v_clean.parse::<i64>() {
                    out.record_num(k, num);
                }
                if let Some(ms) = parse_iso8601_millis(v_clean) {
                    out.record_ts(ms);
                }
            }
        }
        out.add_free_tokens(p);
    }
}

fn tokenize_sql_line(line: &str, out: &mut BlockTokens) {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with("--") { return; }
    let up = trimmed.to_ascii_uppercase();
    for pfx in ["INSERT INTO ", "CREATE TABLE IF NOT EXISTS ", "CREATE TABLE ", "COPY "] {
        if up.starts_with(pfx) {
            let rest = &trimmed[pfx.len()..];
            let tbl = rest.split(|c: char| c.is_ascii_whitespace() || matches!(c, '(' | ';' | '"')).find(|s| !s.is_empty());
            if let Some(t) = tbl {
                let clean = t.trim_matches(|c: char| matches!(c, '"' | '\'' | '`'));
                out.add_field_eq("sql:table", clean);
                out.add_bloom(clean);
            }
        }
    }
    let mut i = 0usize;
    let b = trimmed.as_bytes();
    while i < b.len() {
        if b[i] == b'\'' {
            let st = i + 1;
            i = st;
            while i < b.len() && b[i] != b'\'' { i += 1; }
            if i <= b.len() {
                let val = &trimmed[st..i.min(b.len())];
                if let Some(ms) = parse_iso8601_millis(val) { out.record_ts(ms); }
                out.add_free_tokens(val);
            }
        }
        i += 1;
    }
    out.add_free_tokens(trimmed);
}

/// Extracts inverted terms, Bloom tokens, timestamp bounds, and numeric zone maps from one block.
pub fn extract_block_tokens(path: &str, data: &[u8]) -> Option<BlockTokens> {
    let doc_kind = detect_index_doc_kind(path, data)?;
    let text = std::str::from_utf8(data).ok()?;
    let mut out = BlockTokens::new(doc_kind);
    for line in text.lines() {
        if line.is_empty() { continue; }
        match doc_kind {
            IndexDocKind::Ndjson => tokenize_json_line(line, &mut out),
            IndexDocKind::Log => tokenize_log_line(line, &mut out),
            IndexDocKind::SqlText => tokenize_sql_line(line, &mut out),
            IndexDocKind::Text => {
                tokenize_log_line(line, &mut out);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_iso8601_and_extracts_ndjson_jsonld() {
        let line = r#"{"@type":"OrderEvent","@id":"urn:ord:42","ts":"2026-12-28T10:15:30.250Z","level":"error","status":503,"trace_id":"a1b2c3d4-9999-4444-8888-deadbeef0001"}
"#;
        let bt = extract_block_tokens("events.jsonld", line.as_bytes()).unwrap();
        assert_eq!(bt.doc_kind, IndexDocKind::Ndjson);
        assert!(bt.inv_terms.contains("@type=orderevent"));
        assert!(bt.inv_terms.contains("level=error"));
        assert!(bt.inv_terms.contains("status=503"));
        assert!(bt.bloom_tokens.contains("a1b2c3d4-9999-4444-8888-deadbeef0001"));
        assert_eq!(bt.numeric_zones.get("status"), Some(&(503, 503)));
        assert!(bt.ts_min_ms.is_some());
        assert_eq!(bt.ts_min_ms, bt.ts_max_ms);
    }

    #[test]
    fn extracts_log_and_sql_and_skips_binary() {
        let log = "2026-12-28T12:00:00Z ERROR status=502 latency_ms=412 trace=req-77\n";
        let lt = extract_block_tokens("app.log", log.as_bytes()).unwrap();
        assert_eq!(lt.doc_kind, IndexDocKind::Log);
        assert!(lt.inv_terms.contains("level=error"));
        assert_eq!(lt.numeric_zones.get("latency_ms"), Some(&(412, 412)));

        let sql = "INSERT INTO orders (id, customer_id, ts) VALUES (9001, 'cust_42', '2026-12-28T08:00:00Z');\n";
        let st = extract_block_tokens("dump.sql", sql.as_bytes()).unwrap();
        assert_eq!(st.doc_kind, IndexDocKind::SqlText);
        assert!(st.inv_terms.contains("sql:table=orders"));
        assert!(st.bloom_tokens.contains("cust_42"));

        assert!(extract_block_tokens("blob.bin", &[0xFF, 0x00, 0xFE, 0x01, 0x80]).is_none());
    }
}

