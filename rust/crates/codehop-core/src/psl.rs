//! Public Suffix List lookup with the semantics of tldts 7 (`getDomain(host, { allowPrivateDomains: true })`), the
//! library the Node.js companion uses. The rules in `data/psl-trie.txt` are generated from tldts' own trie
//! (`data/gen-psl.js`), so both see the same list. The nested text form keeps the embedded list small (about
//! 100 KB instead of 160 KB as plain rules), which matters for the WebAssembly build.

use std::sync::OnceLock;

const DATA: &str = include_str!("../data/psl-trie.txt");

/// One trie node: whether a rule ends here, and the children sorted by label.
struct Node {
    rule: bool,
    children: Vec<(&'static str, usize)>,
}

/// Rules and exceptions as two tries (index 0 is each root), as tldts keeps them: a walk only follows the nodes of
/// its own trie.
struct Tries {
    rules: Vec<Node>,
    exceptions: Vec<Node>,
}

/// Parses one line of `psl-trie.txt`: `label[+][(children)]` separated by commas.
fn parse(line: &'static str) -> Vec<Node> {
    fn siblings(s: &'static str, pos: &mut usize, nodes: &mut Vec<Node>, parent: usize) {
        let b = s.as_bytes();
        while *pos < b.len() && b[*pos] != b')' {
            let start = *pos;
            while *pos < b.len() && !matches!(b[*pos], b'+' | b'(' | b',' | b')') {
                *pos += 1;
            }
            let label = &s[start..*pos];
            let idx = nodes.len();
            nodes.push(Node {
                rule: false,
                children: Vec::new(),
            });
            nodes[parent].children.push((label, idx));
            if b.get(*pos) == Some(&b'+') {
                nodes[idx].rule = true;
                *pos += 1;
            }
            if b.get(*pos) == Some(&b'(') {
                *pos += 1;
                siblings(s, pos, nodes, idx);
                *pos += 1; // ')'
            }
            if b.get(*pos) == Some(&b',') {
                *pos += 1;
            }
        }
    }
    let mut nodes = vec![Node {
        rule: false,
        children: Vec::new(),
    }];
    let mut pos = 0;
    siblings(line, &mut pos, &mut nodes, 0);
    for n in &mut nodes {
        n.children.sort_unstable_by_key(|&(label, _)| label);
    }
    nodes
}

fn tries() -> &'static Tries {
    static TRIES: OnceLock<Tries> = OnceLock::new();
    TRIES.get_or_init(|| {
        let mut lines = DATA
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with("//"));
        let rules = parse(lines.next().unwrap_or(""));
        let exceptions = parse(lines.next().unwrap_or(""));
        Tries { rules, exceptions }
    })
}

fn child(nodes: &[Node], node: usize, label: &str) -> Option<usize> {
    let c = &nodes[node].children;
    c.binary_search_by(|&(l, _)| l.cmp(label))
        .ok()
        .map(|i| c[i].1)
}

/// Walks the labels of `host` from the right, as tldts' `walk` does, and returns the label bounds `(start, end)` of
/// the deepest node that is a rule. An exact label wins over `*`; an empty label never matches `*`.
fn walk(host: &str, nodes: &[Node]) -> Option<(usize, usize)> {
    let mut node = 0;
    let mut end = host.len();
    let mut matched = None;
    loop {
        let start = host[..end].rfind('.').map_or(0, |i| i + 1);
        let label = &host[start..end];
        let next = match child(nodes, node, label) {
            Some(n) => n,
            None if !label.is_empty() => match child(nodes, node, "*") {
                Some(n) => n,
                None => break,
            },
            None => break,
        };
        node = next;
        if nodes[node].rule {
            matched = Some((start, end));
        }
        if start == 0 {
            break;
        }
        end = start - 1;
    }
    matched
}

/// The public suffix of a valid, lower-case host name. Without a matching rule the prevailing `*` rule makes the
/// right-most label the suffix.
pub(crate) fn public_suffix(host: &str) -> &str {
    let t = tries();
    // Exceptions have priority and strip their own left-most label ("!www.ck" makes the suffix of www.ck "ck")
    if let Some((_, end)) = walk(host, &t.exceptions) {
        return host.get(end + 1..).unwrap_or("");
    }
    if let Some((start, _)) = walk(host, &t.rules) {
        return &host[start..];
    }
    host.rfind('.').map_or(host, |i| &host[i + 1..])
}

/// The registrable domain (public suffix plus one label) of a valid host name, `None` when the host is itself a
/// public suffix. Mirrors tldts' `getDomain` (leading dots are not part of the comparison).
pub(crate) fn domain(host: &str) -> Option<&str> {
    let suffix = public_suffix(host);
    let leading = host.len() - host.trim_start_matches('.').len();
    if suffix.len() == host.len() - leading {
        return None;
    }
    // The last '.' at or before the character two places in front of the suffix
    let limit = host.len().checked_sub(suffix.len() + 2)?;
    match host[..=limit].rfind('.') {
        None => Some(host),
        Some(dot) => Some(&host[dot + 1..]),
    }
}

/// tldts' `isValidHostname`: length and label rules on UTF-16 code units; ASCII letters must already be lower case.
pub(crate) fn is_valid_hostname(host: &str) -> bool {
    let units: Vec<u16> = host.encode_utf16().collect();
    let len = units.len();
    if len == 0 || len > 255 {
        return false;
    }
    let valid_ascii = |c: u16| (97..=122).contains(&c) || (48..=57).contains(&c) || c > 127;
    let first = units[0];
    if !valid_ascii(first) && first != 46 && first != 95 {
        return false;
    }
    let mut last_dot: isize = -1;
    let mut last_char: i32 = -1;
    for (i, &code) in units.iter().enumerate() {
        if code == 46 {
            if i as isize - last_dot > 64 || last_char == 46 || last_char == 45 {
                return false;
            }
            last_dot = i as isize;
        } else if !(valid_ascii(code) || code == 45 || code == 95)
            || (code == 45 && last_char == 46)
        {
            return false;
        }
        last_char = i32::from(code);
    }
    (len as isize - last_dot - 1) <= 63 && last_char != 45
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_rules_are_loaded() {
        let t = tries();
        // Counts from the header of psl-trie.txt
        assert_eq!(t.rules.iter().filter(|n| n.rule).count(), 11284);
        assert_eq!(t.exceptions.iter().filter(|n| n.rule).count(), 8);
        assert!(DATA.contains("11284 rules"));
    }

    #[test]
    fn suffixes() {
        assert_eq!(public_suffix("example.co.uk"), "co.uk");
        assert_eq!(public_suffix("user.github.io"), "github.io");
        assert_eq!(public_suffix("a.b.ck"), "b.ck");
        assert_eq!(public_suffix("www.ck"), "ck");
        assert_eq!(public_suffix("foo.unknowntld"), "unknowntld");
        assert_eq!(domain("a.b.example.co.uk"), Some("example.co.uk"));
        assert_eq!(domain("co.uk"), None);
        assert_eq!(domain("www.ck"), Some("www.ck"));
        assert_eq!(domain("localhost"), None);
        assert_eq!(domain("withgoogle.com"), None);
    }

    #[test]
    fn hostname_validation() {
        assert!(is_valid_hostname("example.com"));
        assert!(is_valid_hostname("_dmarc.example.com"));
        assert!(is_valid_hostname("bücher.de"));
        assert!(!is_valid_hostname("-a.com"));
        assert!(!is_valid_hostname("a-.com"));
        assert!(!is_valid_hostname("a..com"));
        assert!(!is_valid_hostname("a.-b.com"));
        assert!(!is_valid_hostname("a b.com"));
        assert!(!is_valid_hostname(&format!("{}.com", "a".repeat(64))));
        assert!(is_valid_hostname(&format!("{}.com", "a".repeat(63))));
    }
}
