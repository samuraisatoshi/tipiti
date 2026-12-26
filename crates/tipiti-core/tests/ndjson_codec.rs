// Round-trip, adversarial, fuzz-safety, and router tests for NDJSON codecs (TCOL v1 & TJ2 v2).
use tipiti_core::columnar::{decode_ndjson, encode_ndjson};
use tipiti_core::ndjson_codec::{decode_ndjson_v2, encode_ndjson_v2};
use tipiti_core::router::{ContentKind, classify, looks_like_ndjson};
use tipiti_core::zstd_ffi;

#[test]
fn test_tj2_nested_heterogeneous_github_cloudtrail_otel_roundtrip() {
    let mut s = String::new();
    for i in 0..80u64 {
        if i % 3 == 0 {
            let user = format!("dev-{:03}", i % 11);
            let repo = format!("{user}/svc-{}", i % 7);
            let sha = format!("{:040x}", i * 97 + 13);
            s.push_str(&format!(
                "{{\"id\":\"{}\",\"type\":\"PushEvent\",\"actor\":{{\"id\":{},\"login\":\"{user}\",\"display_login\":\"{user}\",\"url\":\"https://api.github.com/users/{user}\",\"avatar_url\":\"https://avatars.githubusercontent.com/u/{}?\"}},\"repo\":{{\"name\":\"{repo}\",\"url\":\"https://api.github.com/repos/{repo}\"}},\"payload\":{{\"head\":\"{sha}\",\"commits\":[{{\"sha\":\"{sha}\",\"message\":\"feat: item {i} \\\"quoted\\\" \\/ ok\",\"url\":\"https://api.github.com/repos/{repo}/commits/{sha}\"}}]}},\"public\":true,\"created_at\":\"2026-01-01T12:{:02}:{:02}Z\"}}\n",
                34_500_000_000u64 + i, 100_000 + i, 100_000 + i, (i / 60) % 60, i % 60
            ));
        } else if i % 3 == 1 {
            let trace = format!("{:032x}", i * 1_000_003 + 7);
            let span = format!("{:016x}", i * 97 + 3);
            s.push_str(&format!(
                "{{\"eventVersion\":\"1.09\",\"eventSource\":\"s3.amazonaws.com\",\"eventName\":\"GetObject\",\"traceId\":\"{trace}\",\"spanId\":\"{span}\",\"error\":null,\"readOnly\":true,\"latency\":{}.{:02}}}\n",
                1 + (i % 5), i % 100
            ));
        } else {
            s.push_str(&format!(
                "{{\"kind\":\"Event\",\"apiVersion\":\"audit.k8s.io/v1\",\"verb\":\"get\",\"objectRef\":{{\"resource\":\"pods\",\"namespace\":\"prod\",\"name\":\"api-{}\"}},\"responseStatus\":{{\"code\":200}},\"user\":{{\"username\":\"system:node:n-{}\"}},\"stageTimestamp\":\"2026-01-01T12:{:02}:{:02}Z\"}}\n",
                i % 5, i % 3, (i / 60) % 60, i % 60
            ));
        }
    }
    let raw = s.as_bytes();
    let enc = encode_ndjson_v2(raw, 3).expect("should encode heterogeneous nested NDJSON");
    let dec = decode_ndjson_v2(&enc, raw.len()).expect("should decode TJ2");
    assert_eq!(dec, raw);
    let zraw = zstd_ffi::compress(raw, 3).expect("zstd raw");
    assert!(enc.len() < zraw.len(), "TJ2 ({}) should beat raw zstd -3 ({})", enc.len(), zraw.len());
}

#[test]
fn test_tj2_byte_exact_edge_cases_and_crlf() {
    let cases = [
        "{\"a\":-0,\"b\":+42,\"c\":007,\"d\":1e+5,\"e\":1.00,\"f\":18446744073709551615,\"g\":\"\\u0041\\/\\uD800\",\"a\":true,\"h\":false,\"i\":null,\"j\":\"café 🚀\"}",
        " { \"x\" :  [ 1 , -2.50 , \"héllo\" ] , \"y\" : \"\\t\\n\\\"\\\\\" } ",
    ];
    let mut raw = Vec::new();
    for i in 0..24 {
        raw.extend_from_slice(cases[i % 2].as_bytes());
        if i % 2 == 0 { raw.extend_from_slice(b"\r\n"); } else if i + 1 < 24 { raw.push(b'\n'); }
    }
    if let Some(enc) = encode_ndjson_v2(&raw, 3) {
        let dec = decode_ndjson_v2(&enc, raw.len()).expect("decode edge cases");
        assert_eq!(dec, raw);
    }
    // Deep nesting > 64 must bail out safely without recursion/stack overflow.
    let deep = format!("{}{}\n", "[".repeat(120), "]".repeat(120)).repeat(16);
    assert!(encode_ndjson_v2(deep.as_bytes(), 3).is_none());
    // Embedded NUL or control byte < 0x20 (other than \t\n\r) must bail out cleanly.
    let mut with_ctrl = cases[0].repeat(16).into_bytes();
    with_ctrl.push(b'\n');
    with_ctrl[10] = 0x01;
    assert!(encode_ndjson_v2(&with_ctrl, 3).is_none());
}

#[test]
fn test_tj2_rejects_malicious_headers_and_bad_perm() {
    // Bad magic
    assert!(decode_ndjson_v2(b"NOPE\x00\x00\x00\x00\x00\x00", 16).is_err());
    // Huge line count exceeding expected_raw_len
    let mut bad_lines = b"TJ2\x01\x00".to_vec();
    bad_lines.extend_from_slice(&999_999u32.to_le_bytes());
    bad_lines.push(10);
    assert!(decode_ndjson_v2(&bad_lines, 32).is_err());
    // Cumulative stream raw_len exceeding budget before decompression
    let mut bad_sum = b"TJ2\x01\x00".to_vec();
    bad_sum.extend_from_slice(&1u32.to_le_bytes());
    bad_sum.push(10);
    for _ in 0..10 {
        bad_sum.push(0);
        bad_sum.extend_from_slice(&50_000_000u32.to_le_bytes());
        bad_sum.extend_from_slice(&0u32.to_le_bytes());
    }
    assert!(decode_ndjson_v2(&bad_sum, 64).is_err());
    // Duplicate/invalid permutation index
    let mut p = b"TJ2\x01\x02".to_vec(); // has_perm=1
    p.extend_from_slice(&2u32.to_le_bytes());
    p.push(11);
    let streams: [&[u8]; 11] = [b"{}\n{}", b"", b"", b"", b"\x00", b"", b"", b"\x00", b"", b"", b"\x00\x00"];
    for s in streams {
        p.push(0);
        p.extend_from_slice(&(s.len() as u32).to_le_bytes());
        p.extend_from_slice(&(s.len() as u32).to_le_bytes());
    }
    for s in streams { p.extend_from_slice(s); }
    assert!(decode_ndjson_v2(&p, 5).is_err());
}

#[test]
fn test_tcol_v1_rejects_non_canonical_ints_and_oom_headers() {
    let non_canon = "{\"a\":-0}\n{\"a\":-0}\n{\"a\":-0}\n{\"a\":-0}\n";
    assert!(encode_ndjson(non_canon.as_bytes()).is_none());
    let plus_int = "{\"a\":+42}\n{\"a\":+42}\n{\"a\":+42}\n{\"a\":+42}\n";
    assert!(encode_ndjson(plus_int.as_bytes()).is_none());
    let lead_zero = "{\"a\":007}\n{\"a\":007}\n{\"a\":007}\n{\"a\":007}\n";
    assert!(encode_ndjson(lead_zero.as_bytes()).is_none());
    // Untrusted huge nrows/ncols must fail without OOM
    let mut oom = b"TCOL\x01".to_vec();
    oom.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0x7F, 0xFF, 0xFF, 0xFF, 0x7F]);
    assert!(decode_ndjson(&oom, 64).is_err());
}

#[test]
fn test_router_content_based_ndjson_detection() {
    let nd = b"\xEF\xBB\xBF{\"id\":1,\"ok\":true}\r\n{\"id\":2,\"ok\":false}\r\n";
    assert!(looks_like_ndjson(nd));
    assert_eq!(classify("events.json", nd), ContentKind::StructuredNdjson);
    assert_eq!(classify("events.log", nd), ContentKind::StructuredNdjson);
    // Pretty-printed JSON must NOT be classified as NDJSON.
    let pretty = b"{\n  \"id\": 1,\n  \"ok\": true\n}\n";
    assert!(!looks_like_ndjson(pretty));
    assert_eq!(classify("config.json", pretty), ContentKind::TextOrCode);
    // Rust/C braces must NOT be classified as NDJSON.
    let code = b"fn main() {\n    println!(\"hi\");\n}\n";
    assert!(!looks_like_ndjson(code));
}
