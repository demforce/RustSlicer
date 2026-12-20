//! Streaming XML for the subset of OPC/3MF used for printable geometry.
//! Match by the local name so a prefixed core namespace is accepted too.
use quick_xml::{
    Reader, XmlVersion,
    events::{BytesStart, Event},
};
use std::borrow::Cow;

const XML: &str = "XML 3MF non valido.";
pub(super) fn walk(
    data: &[u8],
    root: &[u8],
    mut visit: impl FnMut(&[u8], &[u8], &BytesStart) -> Result<(), String>,
) -> Result<(), String> {
    walk_values(data, root, None, |path, name, tag, _| {
        visit(path, name, tag)
    })
}

pub(super) fn walk_values(
    data: &[u8],
    root: &[u8],
    leaf: Option<&[u8]>,
    mut visit: impl FnMut(&[u8], &[u8], &BytesStart, &str) -> Result<(), String>,
) -> Result<(), String> {
    let mut reader = Reader::from_reader(data);
    let mut stack = Vec::new();
    let mut path = Vec::new();
    let mut seen = false;
    loop {
        let event = reader.read_event().map_err(|_| XML)?;
        match &event {
            Event::Start(tag) | Event::Empty(tag) => {
                let local = tag.local_name();
                let name = local.as_ref();
                if stack.len() >= 64 || name.is_empty() || name.len() > 256 {
                    return Err(XML.into());
                }
                if stack.is_empty() {
                    if seen || name != root {
                        return Err(XML.into());
                    }
                    seen = true;
                }
                if Some(name) == leaf && matches!(event, Event::Start(_)) {
                    // Range options are scalar values, never nested markup.
                    let text = reader.read_text(tag.name()).map_err(|_| XML)?;
                    if text.contains(&b'<') {
                        return Err(XML.into());
                    }
                    visit(&path, name, tag, &text.decode().map_err(|_| XML)?)?;
                    continue;
                }
                visit(&path, name, tag, "")?;
                if matches!(event, Event::Start(_)) {
                    stack.push(path.len());
                    if !path.is_empty() {
                        path.push(b'/');
                    }
                    path.extend_from_slice(name);
                }
            }
            Event::End(_) => {
                path.truncate(stack.pop().ok_or(XML)?);
            }
            Event::DocType(_) => return Err("DTD non consentita nel 3MF.".into()),
            Event::Eof => {
                return if seen && stack.is_empty() {
                    Ok(())
                } else {
                    Err(XML.into())
                };
            }
            Event::Text(t) if stack.is_empty() && !t.iter().all(u8::is_ascii_whitespace) => {
                return Err(XML.into());
            }
            _ => {}
        }
    }
}

pub(super) fn attr<'a>(tag: &'a BytesStart, key: &[u8]) -> Result<Option<Cow<'a, str>>, String> {
    let mut result = None;
    for a in tag.attributes() {
        let a = a.map_err(|_| XML)?;
        if a.key.local_name().as_ref() == key {
            if result.is_some() {
                return Err(XML.into());
            }
            result = Some(
                a.normalized_value(XmlVersion::Implicit1_0)
                    .map_err(|_| XML)?,
            );
        }
    }
    Ok(result)
}
pub(super) fn required<'a>(tag: &'a BytesStart, key: &[u8]) -> Result<Cow<'a, str>, String> {
    attr(tag, key)?
        .ok_or_else(|| format!("Attributo 3MF mancante: {}", String::from_utf8_lossy(key)))
}

pub(super) fn id(tag: &BytesStart, key: &[u8]) -> Result<u32, String> {
    required(tag, key)?
        .parse()
        .ok()
        .filter(|n: &u32| *n > 0)
        .ok_or_else(|| "Identificatore 3MF non valido.".into())
}
