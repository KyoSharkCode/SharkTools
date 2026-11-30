//! Release notes, written in Markdown, turned into lines the interface can draw.

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Heading(String),
    Bullet(String),
    Text(String),
    /// Empty line between paragraphs.
    Gap,
}

/// Removes emphasis marks, code ticks and link addresses: `[texto](url)` → `texto`.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        let after = &rest[start + 1..];
        let link = after.find("](").and_then(|mid| {
            let end = after[mid + 2..].find(')')?;
            Some((&after[..mid], mid + 2 + end + 1))
        });
        match link {
            Some((label, consumed)) if !label.contains('[') => {
                out.push_str(&rest[..start]);
                out.push_str(label);
                rest = &after[consumed..];
            }
            _ => {
                out.push_str(&rest[..=start]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "").replace("__", "").replace('`', "").trim().to_string()
}

/// The notes as lines. Unknown Markdown is shown as plain text.
pub fn lines(markdown: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for raw in markdown.lines() {
        let text = raw.trim();
        let line = if text.is_empty() {
            Line::Gap
        } else if text.starts_with('#') {
            Line::Heading(plain(text.trim_start_matches('#')))
        } else if let Some(item) = text.strip_prefix("- ").or_else(|| text.strip_prefix("* ")) {
            Line::Bullet(plain(item))
        } else if text.chars().all(|c| c == '-' || c == '*' || c == '_') && text.len() >= 3 {
            Line::Gap
        } else {
            Line::Text(plain(text))
        };
        // No gaps at the start nor two in a row.
        if line == Line::Gap && matches!(lines.last(), None | Some(Line::Gap)) {
            continue;
        }
        lines.push(line);
    }
    while lines.last() == Some(&Line::Gap) {
        lines.pop();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_headings_bullets_and_text() {
        let notes = "\n## Novedades\n\n- **Rápido**: usa `NVENC`.\n* Ver [la guía](https://x.y/z) nueva\n\n\n---\nTexto [suelto.\n";
        assert_eq!(
            lines(notes),
            vec![
                Line::Heading("Novedades".into()),
                Line::Gap,
                Line::Bullet("Rápido: usa NVENC.".into()),
                Line::Bullet("Ver la guía nueva".into()),
                Line::Gap,
                Line::Text("Texto [suelto.".into()),
            ]
        );
        assert!(lines("  \n\n").is_empty());
    }
}
