use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag};
use std::collections::BTreeSet;

pub fn links(path: &str, body: &str) -> Vec<String> {
    let mut targets = BTreeSet::new();
    let options = Options::ENABLE_WIKILINKS | Options::ENABLE_FOOTNOTES;
    for event in Parser::new_ext(body, options) {
        let Event::Start(
            Tag::Link {
                link_type,
                dest_url,
                ..
            }
            | Tag::Image {
                link_type,
                dest_url,
                ..
            },
        ) = event
        else {
            continue;
        };
        if matches!(link_type, LinkType::Email | LinkType::Autolink) {
            continue;
        }
        if let Some(target) = normalize(
            path,
            &dest_url,
            matches!(link_type, LinkType::WikiLink { .. }),
        ) {
            targets.insert(target);
        }
    }
    targets.into_iter().collect()
}

fn normalize(path: &str, url: &str, wiki: bool) -> Option<String> {
    let target = url.split(['#', '?']).next()?.trim();
    let target = percent_decode_str(target).decode_utf8().ok()?;
    if target.is_empty()
        || target.starts_with("//")
        || target.contains([':', '\\'])
        || target.contains(char::is_control)
    {
        return None;
    }
    let mut parts = Vec::new();
    if !target.starts_with('/')
        && (!wiki || target.starts_with("./") || target.starts_with("../"))
        && let Some((parent, _)) = path.rsplit_once('/')
    {
        parts.extend(parent.split('/'));
    }
    for part in target.split('/') {
        match part {
            "" | "." => (),
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_targets_not_code_external_links_or_escapes() {
        let body = "[[Title#Heading|shown]] ![[media/img.png|200]] [local](Two%20words.md#part)\n\n\
                    ![parent](../img.png) [outside](../../secret) [web](https://example.com)\n\n\
                    `[[ignored]]`\n\n```\n[code](example)\n```";
        assert_eq!(
            links("a/One.md", body),
            ["Title", "a/Two words.md", "img.png", "media/img.png"]
        );
    }
}
