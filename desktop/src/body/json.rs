use super::{LIMIT, MAX_NODES};
use serde_json::Value;

const MAX_DEPTH: usize = 128;

/// Bound the entire tree before allocation, counting values (including the
/// root at depth zero), not object keys. An empty container has no child.
pub(crate) fn parse_json(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() > LIMIT {
        return Err("JSON > 2 MiB".into());
    }
    let mut stack = Vec::new();
    let (mut string, mut escaped, mut value) = (false, false, true);
    let mut nodes = 0;
    let mut deepest = 0;
    for &byte in bytes {
        if string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                string = false;
            }
            continue;
        }
        if byte.is_ascii_whitespace() {
            continue;
        }
        if value && !matches!(byte, b']' | b'}') {
            if stack.len() > MAX_DEPTH {
                return Err("JSON depth > 128".into());
            }
            nodes += 1;
            if nodes > MAX_NODES {
                return Err("JSON > 200000 nodes".into());
            }
            value = false;
        }
        match byte {
            b'"' => string = true,
            b'[' | b'{' => {
                if stack.len() > MAX_DEPTH {
                    return Err("JSON depth > 128".into());
                }
                stack.push(byte);
                deepest = deepest.max(stack.len());
                value = byte == b'[';
            }
            b']' | b'}' => {
                stack.pop();
                value = false;
            }
            b':' => value = true,
            b',' => value = stack.last() == Some(&b'['),
            _ => {}
        }
    }

    // serde_json admits 127 open containers. Only at the boundary, consume
    // the outer one or two containers here and let serde validate each
    // subtree with its normal recursion guard still enabled.
    const SERDE_CONTAINERS: usize = 127;
    if deepest <= SERDE_CONTAINERS {
        return serde_json::from_slice(bytes).map_err(|e| e.to_string());
    }
    let mut input = bytes;
    let result = read_outer(&mut input, deepest - SERDE_CONTAINERS)?;
    if !skip_space(&mut input).is_empty() {
        return Err("Trailing characters after JSON value".into());
    }
    Ok(result)
}

fn skip_space<'a>(input: &mut &'a [u8]) -> &'a [u8] {
    while matches!(input.first(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
        *input = &input[1..];
    }
    input
}

fn take(input: &mut &[u8], byte: u8) -> bool {
    if skip_space(input).first() != Some(&byte) {
        return false;
    }
    *input = &input[1..];
    true
}

fn read_one<T: serde::de::DeserializeOwned>(input: &mut &[u8]) -> Result<T, String> {
    let mut stream = serde_json::Deserializer::from_slice(input).into_iter::<T>();
    let value = stream
        .next()
        .ok_or("Missing JSON value")?
        .map_err(|e| e.to_string())?;
    *input = &input[stream.byte_offset()..];
    Ok(value)
}

fn read_outer(input: &mut &[u8], levels: usize) -> Result<Value, String> {
    if levels == 0 {
        return read_one(input);
    }
    if take(input, b'[') {
        let mut items = Vec::new();
        if !take(input, b']') {
            loop {
                items.push(read_outer(input, levels - 1)?);
                if take(input, b']') {
                    break;
                }
                if !take(input, b',') {
                    return Err("Expected ',' or ']'".into());
                }
            }
        }
        Ok(Value::Array(items))
    } else if take(input, b'{') {
        let mut fields = serde_json::Map::new();
        if !take(input, b'}') {
            loop {
                let key = read_one::<String>(input)?;
                if !take(input, b':') {
                    return Err("Expected ':' after key".into());
                }
                fields.insert(key, read_outer(input, levels - 1)?);
                if take(input, b'}') {
                    break;
                }
                if !take(input, b',') {
                    return Err("Expected ',' or '}'".into());
                }
            }
        }
        Ok(Value::Object(fields))
    } else {
        read_one(input)
    }
}
