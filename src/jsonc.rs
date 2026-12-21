//! Edits JSON and JSON-with-comments files in place. Only the bytes of the
//! member being changed are rewritten, so comments, key order and formatting
//! elsewhere in the file stay exactly as the user left them.

use serde_json::Value;

#[derive(Debug, PartialEq)]
pub enum Error {
    /// The text is not JSON or JSONC. Carries the byte offset of the problem.
    Syntax(usize),
    /// The top level, or the named member, is not an object.
    NotObject(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Syntax(at) => write!(f, "isn’t valid JSON near byte {at}"),
            Error::NotObject(key) if key.is_empty() => write!(f, "isn’t a JSON object"),
            Error::NotObject(key) => write!(f, "has a “{key}” value that isn’t an object"),
        }
    }
}

struct Member {
    key: String,
    key_start: usize,
    value: Node,
}

enum Node {
    Object {
        open: usize,
        close: usize,
        members: Vec<Member>,
    },
    Other {
        start: usize,
        end: usize,
    },
}

impl Node {
    fn start(&self) -> usize {
        match self {
            Node::Object { open, .. } => *open,
            Node::Other { start, .. } => *start,
        }
    }
    fn end(&self) -> usize {
        match self {
            Node::Object { close, .. } => close + 1,
            Node::Other { end, .. } => *end,
        }
    }
}

/// Nesting deeper than this is treated as malformed. Client configs are a few levels deep.
const MAX_DEPTH: usize = 64;

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn err<T>(&self) -> Result<T, Error> {
        Err(Error::Syntax(self.i))
    }
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }
    fn skip(&mut self) -> Result<(), Error> {
        while let Some(c) = self.peek() {
            match c {
                b' ' | b'\t' | b'\n' | b'\r' => self.i += 1,
                b'/' if self.s.get(self.i + 1) == Some(&b'/') => {
                    while self.peek().is_some_and(|c| c != b'\n') {
                        self.i += 1;
                    }
                }
                b'/' if self.s.get(self.i + 1) == Some(&b'*') => {
                    let Some(end) = self.s[self.i + 2..].windows(2).position(|w| w == b"*/") else {
                        return self.err();
                    };
                    self.i += end + 4;
                }
                _ => return Ok(()),
            }
        }
        Ok(())
    }
    fn string(&mut self) -> Result<String, Error> {
        let start = self.i;
        self.i += 1;
        loop {
            match self.peek() {
                None => return self.err(),
                Some(b'\\') => self.i += 2,
                Some(b'"') => {
                    self.i += 1;
                    let raw = std::str::from_utf8(&self.s[start..self.i])
                        .map_err(|_| Error::Syntax(start))?;
                    return serde_json::from_str(raw).map_err(|_| Error::Syntax(start));
                }
                Some(_) => self.i += 1,
            }
        }
    }
    fn value(&mut self, depth: usize) -> Result<Node, Error> {
        if depth > MAX_DEPTH {
            return self.err();
        }
        self.skip()?;
        let start = self.i;
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => {
                self.i += 1;
                loop {
                    self.skip()?;
                    match self.peek() {
                        Some(b']') => break,
                        Some(b',') => self.i += 1,
                        Some(_) => {
                            self.value(depth + 1)?;
                        }
                        None => return self.err(),
                    }
                }
                self.i += 1;
                Ok(Node::Other { start, end: self.i })
            }
            Some(b'"') => {
                self.string()?;
                Ok(Node::Other { start, end: self.i })
            }
            Some(c) if c == b'-' || c.is_ascii_alphanumeric() => {
                while self
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'+' | b'.'))
                {
                    self.i += 1;
                }
                let raw = std::str::from_utf8(&self.s[start..self.i])
                    .map_err(|_| Error::Syntax(start))?;
                serde_json::from_str::<Value>(raw).map_err(|_| Error::Syntax(start))?;
                Ok(Node::Other { start, end: self.i })
            }
            _ => self.err(),
        }
    }
    fn object(&mut self, depth: usize) -> Result<Node, Error> {
        let open = self.i;
        self.i += 1;
        let mut members = Vec::new();
        loop {
            self.skip()?;
            match self.peek() {
                Some(b'}') => {
                    let close = self.i;
                    self.i += 1;
                    return Ok(Node::Object {
                        open,
                        close,
                        members,
                    });
                }
                Some(b',') if !members.is_empty() => self.i += 1,
                Some(b'"') => {
                    let key_start = self.i;
                    let key = self.string()?;
                    self.skip()?;
                    if self.peek() != Some(b':') {
                        return self.err();
                    }
                    self.i += 1;
                    let value = self.value(depth + 1)?;
                    members.push(Member {
                        key,
                        key_start,
                        value,
                    });
                    self.skip()?;
                    if !matches!(self.peek(), Some(b',' | b'}')) {
                        return self.err();
                    }
                }
                _ => return self.err(),
            }
        }
    }
}

fn parse(text: &str) -> Result<Node, Error> {
    let mut p = Parser {
        s: text.as_bytes(),
        i: 0,
    };
    let root = p.value(0)?;
    p.skip()?;
    if p.i != text.len() {
        return p.err();
    }
    match root {
        Node::Object { .. } => Ok(root),
        Node::Other { .. } => Err(Error::NotObject(String::new())),
    }
}

/// Finds `key` in the object `node`, which the caller calls `label` in errors.
fn find<'a>(node: &'a Node, label: &str, key: &str) -> Result<Option<&'a Member>, Error> {
    let Node::Object { members, .. } = node else {
        return Err(Error::NotObject(label.into()));
    };
    Ok(members.iter().rev().find(|m| m.key == key))
}

fn indent_of(text: &str, at: usize) -> &str {
    let line = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let width = text[line..]
        .bytes()
        .take_while(|c| *c == b' ' || *c == b'\t')
        .count();
    &text[line..line + width]
}

fn pretty(value: &Value, indent: &str) -> String {
    serde_json::to_string_pretty(value)
        .expect("a serde_json::Value always serializes")
        .replace('\n', &format!("\n{indent}"))
}

/// Appends `"name": value` as the last member of `node`.
fn insert(text: &str, node: &Node, name: &str, value: &Value) -> String {
    let Node::Object {
        open,
        close,
        members,
    } = node
    else {
        unreachable!("insert is only called on objects")
    };
    let outer = indent_of(text, *open).to_string();
    let key = serde_json::to_string(name).expect("strings serialize");
    let Some(last) = members.last() else {
        let inner = format!("{outer}  ");
        let entry = format!("{key}: {}", pretty(value, &inner));
        return format!(
            "{}{{\n{inner}{entry}\n{outer}}}{}",
            &text[..*open],
            &text[close + 1..]
        );
    };
    let own_line = text[..last.key_start]
        .trim_end_matches([' ', '\t'])
        .ends_with('\n');
    let (sep, inner) = if own_line {
        let inner = indent_of(text, last.key_start).to_string();
        (format!("\n{inner}"), inner)
    } else {
        (" ".to_string(), format!("{outer}  "))
    };
    let at = last.value.end();
    format!(
        "{},{sep}{key}: {}{}",
        &text[..at],
        pretty(value, &inner),
        &text[at..]
    )
}

/// Returns the value of `root[container][name]`, or None when it is absent.
pub fn get(text: &str, container: &str, name: &str) -> Result<Option<Value>, Error> {
    let root = parse(text)?;
    let Some(c) = find(&root, "", container)? else {
        return Ok(None);
    };
    let Some(m) = find(&c.value, container, name)? else {
        return Ok(None);
    };
    let raw = &text[m.value.start()..m.value.end()];
    // Values with comments inside can't be read by serde; report them as an unreadable entry.
    Ok(Some(serde_json::from_str(raw).unwrap_or(Value::Null)))
}

/// Sets `root[container][name] = value`, creating the container when needed.
pub fn set(text: &str, container: &str, name: &str, value: &Value) -> Result<String, Error> {
    let text = if text.trim().is_empty() { "{}\n" } else { text };
    let root = parse(text)?;
    let out = match find(&root, "", container)? {
        None => insert(text, &root, container, &serde_json::json!({ name: value })),
        Some(c) => match find(&c.value, container, name)? {
            None => insert(text, &c.value, name, value),
            Some(m) => {
                let indent = indent_of(text, m.key_start);
                format!(
                    "{}{}{}",
                    &text[..m.value.start()],
                    pretty(value, indent),
                    &text[m.value.end()..]
                )
            }
        },
    };
    assert_eq!(
        get(&out, container, name).ok().flatten().as_ref(),
        Some(value),
        "jsonc::set produced text that doesn't hold the value"
    );
    Ok(out)
}

/// Removes `root[container][name]`. Text without that member is returned unchanged.
pub fn remove(text: &str, container: &str, name: &str) -> Result<String, Error> {
    let root = parse(text)?;
    let Some(c) = find(&root, "", container)? else {
        return Ok(text.into());
    };
    let Node::Object {
        open,
        close,
        members,
    } = &c.value
    else {
        return Err(Error::NotObject(container.into()));
    };
    let Some(k) = members.iter().rposition(|m| m.key == name) else {
        return Ok(text.into());
    };
    let (start, end) = if let Some(next) = members.get(k + 1) {
        (members[k].key_start, next.key_start)
    } else if k > 0 {
        (members[k - 1].value.end(), members[k].value.end())
    } else {
        (open + 1, *close)
    };
    let out = format!("{}{}", &text[..start], &text[end..]);
    assert!(
        get(&out, container, name).is_ok(),
        "jsonc::remove produced unparsable text"
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_comments_and_order() {
        let text = "// Zed settings\n{\n  \"theme\": \"One\", // dark\n  \"vim_mode\": true,\n}\n";
        let out = set(text, "context_servers", "porty", &json!({"command": "/a"})).unwrap();
        assert_eq!(
            out,
            "// Zed settings\n{\n  \"theme\": \"One\", // dark\n  \"vim_mode\": true,\n  \"context_servers\": {\n    \"porty\": {\n      \"command\": \"/a\"\n    }\n  },\n}\n"
        );
        assert_eq!(
            get(&out, "context_servers", "porty").unwrap(),
            Some(json!({"command": "/a"}))
        );
    }

    #[test]
    fn replaces_and_removes_in_place() {
        let text = "{\n  \"mcpServers\": {\n    \"a\": {\"command\": \"x\"},\n    \"porty\": {\"command\": \"old\"}\n  }\n}\n";
        let out = set(text, "mcpServers", "porty", &json!({"command": "new"})).unwrap();
        assert!(out.contains(
            "\"a\": {\"command\": \"x\"},\n    \"porty\": {\n      \"command\": \"new\"\n    }\n  }"
        ));
        let gone = remove(&out, "mcpServers", "porty").unwrap();
        assert_eq!(
            gone,
            "{\n  \"mcpServers\": {\n    \"a\": {\"command\": \"x\"}\n  }\n}\n"
        );
        let first = remove(text, "mcpServers", "a").unwrap();
        assert_eq!(
            first,
            "{\n  \"mcpServers\": {\n    \"porty\": {\"command\": \"old\"}\n  }\n}\n"
        );
        let only = remove(&first, "mcpServers", "porty").unwrap();
        assert_eq!(only, "{\n  \"mcpServers\": {}\n}\n");
    }

    #[test]
    fn creates_files_and_inserts_into_empty_objects() {
        assert_eq!(
            set("", "servers", "porty", &json!(1)).unwrap(),
            "{\n  \"servers\": {\n    \"porty\": 1\n  }\n}\n"
        );
        assert_eq!(
            set("{\"servers\": {}}", "servers", "porty", &json!(1)).unwrap(),
            "{\"servers\": {\n  \"porty\": 1\n}}"
        );
    }

    #[test]
    fn rejects_malformed_files() {
        assert!(matches!(
            set("{\"a\": }", "m", "p", &json!(1)),
            Err(Error::Syntax(_))
        ));
        assert_eq!(
            set("[]", "m", "p", &json!(1)),
            Err(Error::NotObject(String::new()))
        );
        assert_eq!(
            set("{\"m\": 3}", "m", "p", &json!(1)),
            Err(Error::NotObject("m".into()))
        );
        assert!(matches!(
            set("{\"a\": 1} x", "m", "p", &json!(1)),
            Err(Error::Syntax(_))
        ));
        assert!(matches!(
            set("{/* open", "m", "p", &json!(1)),
            Err(Error::Syntax(_))
        ));
    }

    #[test]
    fn reads_strings_with_escapes() {
        let text = r#"{"m": {"p": {"command": "a \"b\" c\\"}}}"#;
        assert_eq!(
            get(text, "m", "p").unwrap(),
            Some(json!({"command": "a \"b\" c\\"}))
        );
    }
}
