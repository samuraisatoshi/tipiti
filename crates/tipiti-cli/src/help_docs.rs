// Runtime SHA-256-verified embedded help docs (anti-tamper / prompt-injection defense).
use crate::config_hash::{ct_eq, hex_encode, parse_sha256_hex, sha256};

include!(concat!(env!("OUT_DIR"), "/embedded_help.rs"));

pub fn has_hidden_controls(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c,
            '\0' | '\x1b'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
        )
    })
}

pub fn compute_manifest_sha256(topics: &[HelpTopic]) -> [u8; 32] {
    let mut buf = Vec::with_capacity(topics.len() * 64);
    for t in topics {
        let live_digest = sha256(t.content.as_bytes());
        buf.extend_from_slice(&(t.id.len() as u32).to_le_bytes());
        buf.extend_from_slice(t.id.as_bytes());
        buf.extend_from_slice(&(t.content.len() as u64).to_le_bytes());
        buf.extend_from_slice(&live_digest);
    }
    sha256(&buf)
}

pub fn verify_topic(t: &HelpTopic) -> Result<[u8; 32], String> {
    if t.content.len() != t.byte_len || has_hidden_controls(t.content) {
        return Err(format!(
            "SECURITY: embedded help integrity failure on topic '{}' (size or hidden control check)",
            t.id
        ));
    }
    let actual = sha256(t.content.as_bytes());
    if !ct_eq(&actual, &t.sha256) {
        return Err(format!(
            "SECURITY: embedded help integrity failure on topic '{}' (SHA-256 mismatch)",
            t.id
        ));
    }
    Ok(actual)
}

pub fn verify_all_topics(
    topics: &[HelpTopic],
    expected_manifest: &[u8; 32],
    external_pin: Option<[u8; 32]>,
) -> Result<[u8; 32], String> {
    for t in topics {
        verify_topic(t)?;
    }
    let live_manifest = compute_manifest_sha256(topics);
    if !ct_eq(&live_manifest, expected_manifest) {
        return Err("SECURITY: embedded help manifest integrity failure (SHA-256 mismatch)".into());
    }
    if let Some(pin) = external_pin
        && !ct_eq(&live_manifest, &pin)
    {
        return Err(format!(
            "SECURITY: embedded help manifest pin mismatch: expected {}, got {}",
            hex_encode(&pin),
            hex_encode(&live_manifest)
        ));
    }
    Ok(live_manifest)
}

fn find_topic<'a>(topics: &'a [HelpTopic], query: &str) -> Option<&'a HelpTopic> {
    let q = query.trim().to_ascii_lowercase();
    topics.iter().find(|t| {
        t.id.eq_ignore_ascii_case(&q) || t.aliases.iter().any(|a| a.eq_ignore_ascii_case(&q))
    })
}

fn print_index(manifest_sha: &[u8; 32]) {
    println!("Tipiti embedded agent documentation (SHA-256 verified at runtime)");
    println!("manifest_sha256: {}", hex_encode(manifest_sha));
    println!();
    println!("Topics:");
    for t in HELP_TOPICS {
        let al = t.aliases.join(", ");
        let short = &hex_encode(&t.sha256)[..12];
        println!("  {:<9} ({al:<26})  {:>5} B  sha256:{short}...  {}", t.id, t.byte_len, t.summary);
    }
    println!();
    println!("Usage:");
    println!("  tipiti help <topic>                        Print verified embedded topic");
    println!("  tipiti --help <topic>                      Alias for 'tipiti help <topic>'");
    println!("  tipiti help --manifest                     Print full SHA-256 table");
    println!("  tipiti help --all                          Print all agent guide topics");
    println!("  tipiti help <topic> --expect-manifest HEX  Pin root manifest against binary swap");
}

fn print_manifest(manifest_sha: &[u8; 32]) {
    println!("manifest_sha256: {}", hex_encode(manifest_sha));
    for t in HELP_TOPICS {
        println!("{}  {}  sha256:{}  {}", t.id, t.byte_len, hex_encode(&t.sha256), t.summary);
    }
}

pub fn cmd_help(args: &[String]) -> Result<(), String> {
    let (mut show_manifest, mut show_all, mut topic_arg, mut pin) = (false, false, None::<String>, None);
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--manifest" | "--verify" => show_manifest = true,
            "--all" => show_all = true,
            "--expect-manifest" => {
                i += 1;
                let v = args.get(i).ok_or("--expect-manifest requires a 64-char SHA-256 hex digest")?;
                pin = Some(parse_sha256_hex(v)?);
            }
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for help")),
            p if topic_arg.is_none() => topic_arg = Some(p.to_string()),
            _ => return Err("usage: tipiti help [topic|--manifest|--all] [--expect-manifest HEX]".into()),
        }
        i += 1;
    }
    if pin.is_none()
        && let Ok(v) = std::env::var("TIPITI_HELP_MANIFEST_SHA256")
        && !v.trim().is_empty()
    {
        pin = Some(parse_sha256_hex(&v)?);
    }

    // Verify every embedded topic and root manifest BEFORE emitting any output.
    let manifest_sha = verify_all_topics(HELP_TOPICS, &HELP_MANIFEST_SHA256, pin)?;

    if show_manifest {
        print_manifest(&manifest_sha);
        return Ok(());
    }
    if show_all {
        for t in HELP_TOPICS {
            if matches!(t.id, "agent" | "yaml" | "profiles" | "crypto" | "mount") {
                println!("=== TOPIC: {} (sha256:{}) ===", t.id, hex_encode(&t.sha256));
                print!("{}", t.content);
                if !t.content.ends_with('\n') { println!(); }
                println!();
            }
        }
        return Ok(());
    }
    let Some(name) = topic_arg else {
        print_index(&manifest_sha);
        return Ok(());
    };
    if name.eq_ignore_ascii_case("topics") {
        print_index(&manifest_sha);
        return Ok(());
    }
    let Some(topic) = find_topic(HELP_TOPICS, &name) else {
        let avail: Vec<&str> = HELP_TOPICS.iter().map(|t| t.id).collect();
        return Err(format!("unknown help topic '{name}' (available: {})", avail.join(", ")));
    };
    print!("{}", topic.content);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_topics_verify_cleanly_and_pin_works() {
        let m = verify_all_topics(HELP_TOPICS, &HELP_MANIFEST_SHA256, None).unwrap();
        assert_eq!(m, HELP_MANIFEST_SHA256);
        assert!(verify_all_topics(HELP_TOPICS, &HELP_MANIFEST_SHA256, Some(m)).is_ok());
        let mut wrong = m;
        wrong[0] ^= 0x01;
        assert!(verify_all_topics(HELP_TOPICS, &HELP_MANIFEST_SHA256, Some(wrong)).unwrap_err().contains("pin mismatch"));
        assert!(verify_all_topics(HELP_TOPICS, &wrong, None).unwrap_err().contains("manifest integrity failure"));
    }

    #[test]
    fn detects_content_tamper_and_prompt_injection_controls() {
        let orig = &HELP_TOPICS[0];
        let tampered = HelpTopic { content: "tampered content!", ..*orig };
        assert!(verify_topic(&tampered).unwrap_err().contains("integrity failure"));

        for bad in ["hi\u{202E}evil", "hi\u{200B}zero", "hi\x1b[31mred", "hi\0nul"] {
            let injected = HelpTopic {
                id: "inj",
                aliases: &[],
                summary: "inj",
                content: bad,
                sha256: sha256(bad.as_bytes()),
                byte_len: bad.len(),
            };
            assert!(verify_topic(&injected).unwrap_err().contains("hidden control"));
        }
    }
}
