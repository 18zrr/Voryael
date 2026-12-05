//! Browser's offline document-input milestone. No layout or script execution.

use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};
use html5ever::{ns, parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{NodeData, RcDom};

#[path = "../servo/encoding.rs"]
mod encoding;

/// A parsed local HTML document. `RcDom` is a test tree sink, not Servo's live DOM.
pub struct Document {
    dom: RcDom,
    /// Encoding used to decode the input byte stream.
    pub encoding: &'static Encoding,
}

impl Document {
    /// Walk the parsed body in document order for the desktop's reader view.
    /// Use an explicit stack: nesting depth is controlled by the document.
    pub fn visit_blocks(&self, base: &url::Url, mut emit: impl FnMut(u8,&str,&str)) {
        enum Action { Node(markup5ever_rcdom::Handle, u8, Option<String>), Break }
        let mut pending = vec![Action::Node(self.dom.document.clone(), 0, None)];
        let mut text = String::new();
        let mut style = (0, None);
        let flush = |text: &mut String, style: &(u8,Option<String>), emit: &mut dyn FnMut(u8,&str,&str)| {
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !line.is_empty() { emit(style.0, &line, style.1.as_deref().unwrap_or("")); }
            text.clear();
        };
        while let Some(action) = pending.pop() {
            let Action::Node(node, mut kind, mut href) = action else {
                flush(&mut text, &style, &mut emit);
                continue;
            };
            match &node.data {
                NodeData::Text { contents } => {
                    if kind != style.0 || href != style.1 { flush(&mut text,&style,&mut emit); }
                    style = (kind, href);
                    text.push_str(&contents.borrow());
                    continue;
                }
                NodeData::Element {name,attrs,..} => {
                    let tag: &str = &name.local;
                    if matches!(tag,"head"|"script"|"style"|"template"|"svg"|"iframe") ||
                        attrs.borrow().iter().any(|a| &*a.name.local == "hidden") { continue; }
                    if matches!(tag,"h1"|"h2"|"h3"|"h4"|"h5"|"h6") { kind = 1; }
                    if tag == "a" {
                        let attrs = attrs.borrow();
                        if let Some(target) = attrs.iter().find(|a| &*a.name.local == "href")
                            .and_then(|a| base.join(&a.value).ok())
                            .filter(|u| matches!(u.scheme(),"http"|"https") || base.scheme()=="file" && u.scheme()=="file") {
                            kind = 2; href = Some(target.to_string());
                        }
                    }
                    if matches!(tag,"p"|"div"|"li"|"br"|"hr"|"tr"|"section"|"article"|"header"|"pre") || tag.starts_with('h') {
                        flush(&mut text,&style,&mut emit);
                        pending.push(Action::Break);
                    }
                }
                _ => {}
            }
            pending.extend(node.children.borrow().iter().rev().map(|n| Action::Node(n.clone(),kind,href.clone())));
        }
        flush(&mut text,&style,&mut emit);
    }

    /// Parse local HTML bytes without fetching subresources or running scripts.
    pub fn parse(bytes: &[u8]) -> Self {
        let prefix = &bytes[..bytes.len().min(1024)];
        let (encoding, skip) = Encoding::for_bom(bytes).unwrap_or_else(|| {
            let detected = encoding::prescan_the_byte_stream_to_determine_the_encoding(prefix)
                .or_else(|| encoding::get_xml_encoding(prefix))
                .unwrap_or_else(|| {
                    if std::str::from_utf8(bytes).is_ok() { UTF_8 } else { WINDOWS_1252 }
                });
            (detected, 0)
        });
        let (text, _) = encoding.decode_without_bom_handling(&bytes[skip..]);
        let dom = parse_document(RcDom::default(), Default::default()).one(text.as_ref());
        Self { dom, encoding }
    }

    /// First HTML title in tree order, with HTML whitespace collapsed.
    pub fn title(&self) -> Option<String> {
        let mut pending = vec![self.dom.document.clone()];
        while let Some(node) = pending.pop() {
            if matches!(&node.data, NodeData::Element { name, .. }
                if name.ns == ns!(html) && name.local == html5ever::local_name!("title")) {
                let mut title = String::new();
                for child in node.children.borrow().iter() {
                    if let NodeData::Text { contents } = &child.data {
                        title.push_str(&contents.borrow());
                    }
                }
                return Some(title.split([' ', '\t', '\n', '\r', '\x0c'])
                    .filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" "));
            }
            pending.extend(node.children.borrow().iter().rev().cloned());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_builder_decodes_title_and_skips_comments_and_foreign_elements() {
        let doc = Document::parse(b"<!--<title>comment</title>--><svg><title>SVG</title></svg>\
            <TITLE>  C&amp;C&#33; \n news</title>");
        assert_eq!(doc.title().as_deref(), Some("C&C! news"));
        assert!(Document::parse(b"<script>'<title>no</title>'</script>").title().is_none());
    }

    #[test]
    fn bom_overrides_meta_and_charset_prescan_respects_its_bound() {
        let doc = Document::parse(b"\xef\xbb\xbf<meta charset=windows-1252><title>\xc3\xa9</title>");
        assert_eq!(doc.encoding, UTF_8);
        assert_eq!(doc.title().as_deref(), Some("é"));
        let mut bytes = vec![b' '; 1024];
        bytes.extend_from_slice(b"<meta charset=windows-1252><title>\xc3\xa9</title>");
        assert_eq!(Document::parse(&bytes).title().as_deref(), Some("é"));
        let doc = Document::parse(b"<!--<meta charset=utf-8>--><META charset=windows-1252><title>\x80");
        assert_eq!(doc.encoding, WINDOWS_1252);
        assert_eq!(doc.title().as_deref(), Some("€"));
    }
}
