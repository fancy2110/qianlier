//! Decode a copy for display. The stored payload is the source of truth for Hex.
use super::LIMIT;
use encoding_rs::Encoding;
use flate2::{Decompress, FlushDecompress, Status};
use std::{borrow::Cow, collections::HashMap, io::Read};

pub(crate) type Headers = HashMap<String, Vec<String>>;

pub(crate) fn values<'a>(headers: &'a Headers, name: &'a str) -> impl Iterator<Item = &'a str> {
    headers
        .iter()
        .filter(move |(k, _)| k.eq_ignore_ascii_case(name))
        .flat_map(|(_, vs)| vs.iter().map(|s| s.trim()))
}

pub(crate) fn content_type<'a>(headers: &'a Headers, mime: Option<&'a str>) -> &'a str {
    mime.filter(|m| !m.trim().is_empty())
        .or_else(|| values(headers, "content-type").next())
        .unwrap_or_default()
}

#[derive(Debug)]
pub(crate) enum Failure {
    Unsupported,
    TooManyCodings,
    Corrupt,
    Limit,
    Charset,
    Binary,
}

fn bounded(reader: impl Read) -> Result<Vec<u8>, Failure> {
    let mut output = Vec::new();
    reader
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut output)
        .map_err(|_| Failure::Corrupt)?;
    if output.len() > LIMIT {
        return Err(Failure::Limit);
    }
    Ok(output)
}

fn inflate(bytes: &[u8]) -> Result<Vec<u8>, Failure> {
    // Some HTTP servers send raw DEFLATE. Never retry a corrupt zlib
    // stream as raw data, or accept EOF without a complete final block.
    let zlib = bytes.len() >= 2
        && bytes[0] & 15 == 8
        && u16::from_be_bytes([bytes[0], bytes[1]]).is_multiple_of(31);
    let mut decoder = Decompress::new(zlib);
    let mut out = Vec::with_capacity(LIMIT + 1);
    let status = decoder
        .decompress_vec(bytes, &mut out, FlushDecompress::Finish)
        .map_err(|_| Failure::Corrupt)?;
    if out.len() > LIMIT {
        return Err(Failure::Limit);
    }
    if status != Status::StreamEnd || decoder.total_in() != bytes.len() as u64 {
        return Err(Failure::Corrupt);
    }
    Ok(out)
}

pub(crate) fn decode<'a>(
    headers: &Headers,
    bytes: &'a [u8],
    complete: bool,
) -> Result<Cow<'a, [u8]>, Failure> {
    if bytes.len() > LIMIT {
        return Err(Failure::Limit);
    }
    let mut codings = values(headers, "content-encoding")
        .flat_map(|s| s.split(','))
        .map(str::trim)
        .take(4)
        .collect::<Vec<_>>();
    if codings.len() > 3 {
        return Err(Failure::TooManyCodings);
    }
    let mut data = Cow::Borrowed(bytes);
    while let Some(coding) = codings.pop() {
        if coding.eq_ignore_ascii_case("identity") {
            continue;
        }
        if !complete {
            return Err(Failure::Corrupt);
        }
        data = Cow::Owned(match coding.to_ascii_lowercase().as_str() {
            "gzip" | "x-gzip" => bounded(flate2::read::MultiGzDecoder::new(data.as_ref()))?,
            "deflate" => inflate(&data)?,
            "br" => {
                let mut reader = brotli_decompressor::Decompressor::new(data.as_ref(), 8192);
                let result = bounded(&mut reader)?;
                if !reader.get_ref().is_empty()
                    || reader.read(&mut [0]).map_err(|_| Failure::Corrupt)? != 0
                {
                    return Err(Failure::Corrupt);
                }
                result
            }
            _ => return Err(Failure::Unsupported),
        });
    }
    Ok(data)
}

pub(crate) fn text<'a>(content_type: &str, bytes: &'a [u8]) -> Result<Cow<'a, str>, Failure> {
    let charset = content_type
        .split(';')
        .skip(1)
        .filter_map(|s| s.split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("charset"))
        .map(|(_, v)| v.trim().trim_matches(['"', '\'']));
    let (encoding, offset) = match Encoding::for_bom(bytes) {
        Some((enc, n)) if bytes.len() > n => (enc, n),
        _ => match charset {
            Some(name) if !name.eq_ignore_ascii_case("binary") => (
                Encoding::for_label_no_replacement(name.as_bytes()).ok_or(Failure::Charset)?,
                0,
            ),
            _ => (encoding_rs::UTF_8, 0),
        },
    };
    let text = encoding
        .decode_without_bom_handling_and_without_replacement(&bytes[offset..])
        .ok_or(if charset.is_some() {
            Failure::Charset
        } else {
            Failure::Binary
        })?;
    if text.len() > LIMIT {
        return Err(Failure::Limit);
    }
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{c}'))
    {
        return Err(Failure::Binary);
    }
    Ok(text)
}
