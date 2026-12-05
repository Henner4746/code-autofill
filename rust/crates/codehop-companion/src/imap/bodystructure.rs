//! BODYSTRUCTURE (RFC 3501 7.4.2) as a tree of parts, numbered and shaped as imapflow returns it, which is what the
//! part planning of the Node.js companion (gmail-body.js) was written against:
//! - the message itself has no part number; the children of a multipart are "1", "2", their children "1.1" ...;
//! - a message/rfc822 part has one child, the embedded message's body, which carries the same part number;
//! - types, encodings, dispositions and parameter names are lower case.

use super::proto::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BodyNode {
    pub part: Option<String>,
    /// `type/subtype`, lower case
    pub type_: String,
    pub parameters: Vec<(String, String)>,
    pub encoding: Option<String>,
    pub size: Option<u64>,
    pub disposition: Option<String>,
    pub disposition_parameters: Vec<(String, String)>,
    pub child_nodes: Vec<BodyNode>,
}

impl BodyNode {
    pub fn is_multipart(&self) -> bool {
        self.type_.starts_with("multipart/")
    }
}

fn text(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::text)
}

fn params(v: Option<&Value>) -> Vec<(String, String)> {
    let Some(list) = v.and_then(Value::as_list) else {
        return Vec::new();
    };
    list.chunks(2)
        .filter_map(|kv| {
            let k = kv.first()?.text()?.to_lowercase();
            let v = kv.get(1).and_then(Value::text).unwrap_or_default();
            Some((k, v))
        })
        .collect()
}

/// `("inline" ("filename" "a.txt"))` or NIL
fn disposition(v: Option<&Value>) -> (Option<String>, Vec<(String, String)>) {
    match v.and_then(Value::as_list) {
        Some(list) if !list.is_empty() => (
            list[0].text().map(|s| s.to_lowercase()),
            params(list.get(1)),
        ),
        _ => (None, Vec::new()),
    }
}

/// Parses a BODYSTRUCTURE value. None when it is not a list of the expected shape.
pub fn parse(v: &Value) -> Option<BodyNode> {
    node(v, &[])
}

fn part_of(path: &[u32]) -> Option<String> {
    (!path.is_empty()).then(|| {
        path.iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(".")
    })
}

fn node(v: &Value, path: &[u32]) -> Option<BodyNode> {
    let list = v.as_list()?;
    if list.first().is_some_and(|f| matches!(f, Value::List(_))) {
        // multipart: body parts, then the subtype, then the extension data
        let mut children = Vec::new();
        let mut i = 0;
        while let Some(child @ Value::List(_)) = list.get(i) {
            let mut p = path.to_vec();
            p.push(i as u32 + 1);
            children.push(node(child, &p)?);
            i += 1;
        }
        let subtype = text(list.get(i)).unwrap_or_else(|| "mixed".into());
        let (disp, disp_params) = disposition(list.get(i + 2));
        return Some(BodyNode {
            part: part_of(path),
            type_: format!("multipart/{}", subtype.to_lowercase()),
            parameters: params(list.get(i + 1)),
            disposition: disp,
            disposition_parameters: disp_params,
            child_nodes: children,
            ..BodyNode::default()
        });
    }
    let type_ = format!(
        "{}/{}",
        text(list.first())?.to_lowercase(),
        text(list.get(1))?.to_lowercase()
    );
    let mut n = BodyNode {
        part: part_of(path),
        parameters: params(list.get(2)),
        encoding: text(list.get(5)).map(|s| s.to_lowercase()),
        size: list.get(6).and_then(Value::as_num),
        ..BodyNode::default()
    };
    // Where the extension data starts depends on the type
    let ext = if type_ == "message/rfc822" || type_ == "message/global" {
        // envelope, body, lines
        if let Some(inner) = list.get(8).filter(|v| v.as_list().is_some()) {
            if let Some(child) = node(inner, path) {
                n.child_nodes.push(child);
            }
        }
        10
    } else if type_.starts_with("text/") {
        8
    } else {
        7
    };
    // body-ext-1part: md5, disposition, language, location
    let (disp, disp_params) = disposition(list.get(ext + 1));
    n.disposition = disp;
    n.disposition_parameters = disp_params;
    n.type_ = type_;
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::super::proto::{Response, parse as parse_response};
    use super::*;

    fn bs(text: &str) -> BodyNode {
        let line = format!("* 1 FETCH (BODYSTRUCTURE {text})");
        let Response::Fetch { items, .. } = parse_response(line.as_bytes()).unwrap() else {
            panic!()
        };
        parse(&items[0].1).unwrap()
    }

    #[test]
    fn single_part() {
        let n =
            bs(r#"("TEXT" "PLAIN" ("CHARSET" "utf-8") NIL NIL "BASE64" 1234 20 NIL NIL NIL NIL)"#);
        assert_eq!(n.part, None);
        assert_eq!(n.type_, "text/plain");
        assert_eq!(n.parameters, [("charset".to_string(), "utf-8".to_string())]);
        assert_eq!(n.encoding.as_deref(), Some("base64"));
        assert_eq!(n.size, Some(1234));
        assert_eq!(n.disposition, None);
    }

    #[test]
    fn nested_multipart_with_attachment_and_message() {
        let n = bs(concat!(
            r#"((("TEXT" "PLAIN" ("CHARSET" "utf-8") NIL NIL "QUOTED-PRINTABLE" 10 1 NIL NIL NIL NIL)"#,
            r#"("TEXT" "HTML" ("CHARSET" "utf-8") NIL NIL "7BIT" 20 1 NIL NIL NIL NIL) "ALTERNATIVE" ("BOUNDARY" "a") NIL NIL NIL)"#,
            r#"("APPLICATION" "PDF" ("NAME" "r.pdf") NIL NIL "BASE64" 5000 NIL ("ATTACHMENT" ("FILENAME" "r.pdf")) NIL NIL)"#,
            r#"("MESSAGE" "RFC822" NIL NIL NIL "7BIT" 300 (NIL NIL NIL NIL NIL NIL NIL NIL NIL NIL) "#,
            r#"(("TEXT" "PLAIN" NIL NIL NIL "7BIT" 5 1 NIL NIL NIL NIL)("TEXT" "HTML" NIL NIL NIL "7BIT" 5 1 NIL NIL NIL NIL) "ALTERNATIVE" ("BOUNDARY" "i") NIL NIL NIL) "#,
            r#"8 NIL ("INLINE" NIL) NIL NIL)"#,
            r#" "MIXED" ("BOUNDARY" "m") NIL NIL NIL)"#
        ));
        assert_eq!(n.type_, "multipart/mixed");
        assert_eq!(n.part, None);
        let alt = &n.child_nodes[0];
        assert_eq!(
            (alt.part.as_deref(), alt.type_.as_str()),
            (Some("1"), "multipart/alternative")
        );
        assert_eq!(alt.child_nodes[1].part.as_deref(), Some("1.2"));
        assert_eq!(
            alt.child_nodes[0].encoding.as_deref(),
            Some("quoted-printable")
        );
        let pdf = &n.child_nodes[1];
        assert_eq!(pdf.disposition.as_deref(), Some("attachment"));
        assert_eq!(
            pdf.disposition_parameters,
            [("filename".into(), "r.pdf".into())]
        );
        let msg = &n.child_nodes[2];
        assert_eq!(
            (msg.part.as_deref(), msg.disposition.as_deref()),
            (Some("3"), Some("inline"))
        );
        let inner = &msg.child_nodes[0];
        assert_eq!(
            (inner.part.as_deref(), inner.type_.as_str()),
            (Some("3"), "multipart/alternative")
        );
        assert_eq!(inner.child_nodes[1].part.as_deref(), Some("3.2"));
    }
}
