// Only definition headers matter here. Never collect tokens or descend recursively
// into arguments, fragment bodies or selection sets.
pub(crate) fn operation<'a>(query: &'a str, selected: Option<&str>) -> Option<(&'a str, &'a str)> {
    let mut tokens = tokens(query).peekable();
    while let Some(first) = tokens.next() {
        let declaration = match first {
            "{" => Some(("query", "")),
            "query" | "mutation" | "subscription" => {
                let name = tokens
                    .next_if(
                        |token| matches!(token.as_bytes()[0], b'a'..=b'z' | b'A'..=b'Z' | b'_'),
                    )
                    .unwrap_or_default();
                Some((first, name))
            }
            "fragment" => None,
            _ => return None,
        };
        if first != "{" {
            // Input objects in variable defaults and directive arguments are
            // inside parentheses and must not start the operation's selection.
            let mut parentheses = 0usize;
            loop {
                match tokens.next()? {
                    "(" => parentheses += 1,
                    ")" => parentheses = parentheses.checked_sub(1)?,
                    "{" if parentheses == 0 => break,
                    _ => {}
                }
            }
        }
        if let Some((kind, name)) = declaration
            && selected.is_none_or(|wanted| wanted == name)
        {
            return Some((kind, name));
        }
        let mut braces = 1;
        while braces > 0 {
            match tokens.next()? {
                "{" => braces += 1,
                "}" => braces -= 1,
                _ => {}
            }
        }
    }
    None
}

fn tokens(mut source: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        loop {
            source = source.trim_start_matches([' ', '\t', '\r', '\n', ',', '\u{feff}']);
            let len = match source.as_bytes().first()? {
                b'#' => {
                    source = &source[source.find(['\r', '\n'])?..];
                    continue;
                }
                b'"' if source.starts_with("\"\"\"") => {
                    source = &source[3..];
                    loop {
                        let end = source.find("\"\"\"")?;
                        let escaped = source[..end].ends_with('\\');
                        source = &source[end + 3..];
                        if !escaped {
                            break;
                        }
                    }
                    continue;
                }
                b'"' => {
                    source = &source[1..];
                    loop {
                        source = &source[source.find(['"', '\\'])?..];
                        if let Some(rest) = source.strip_prefix('"') {
                            source = rest;
                            break;
                        }
                        source = source.get(2..)?;
                    }
                    continue;
                }
                b'a'..=b'z' | b'A'..=b'Z' | b'_' => source
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                    .count(),
                _ => 1,
            };
            let (token, rest) = source.split_at_checked(len)?;
            source = rest;
            return Some(token);
        }
    })
}
