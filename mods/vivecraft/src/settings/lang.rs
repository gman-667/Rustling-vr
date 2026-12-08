//! `org.vivecraft.utils.Lang` / `LangHelper`: Vivecraft's own text
//! (`assets/vivecraft/lang/en_us.lang`, shipped with this crate), and Minecraft's for the keys
//! Vivecraft borrows from it (`options.on`, `gui.back`...).

use std::collections::HashMap;

/// Vivecraft's English text, as Vivecraft ships it.
const EN_US: &str = include_str!("../../assets/lang/en_us.lang");

/// Minecraft's text for the keys Vivecraft's screens use from it.
const MINECRAFT: &[(&str, &str)] = &[
    ("options.on", "ON"),
    ("options.off", "OFF"),
    ("gui.back", "Back"),
    ("gui.done", "Done"),
    ("gui.cancel", "Cancel"),
    ("gui.yes", "Yes"),
    ("gui.no", "No"),
    ("gui.ok", "Ok"),
];

pub struct Lang {
    map: HashMap<String, String>,
}

impl Lang {
    /// Vivecraft's `en_us.lang`.
    pub fn en_us() -> Self {
        let mut map: HashMap<String, String> = MINECRAFT
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        map.extend(parse_lang(EN_US));
        Self { map }
    }

    /// `Lang.get(key)`: the key itself when it has no text.
    pub fn get(&self, key: &str) -> String {
        self.map.get(key).cloned().unwrap_or_else(|| key.to_owned())
    }

    /// Whether `key` has text.
    pub fn has(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    /// `LangHelper.get(key, params...)`: `String.format` of the text (`%s`, `%d`, `%1$s`).
    pub fn format(&self, key: &str, params: &[&str]) -> String {
        format_java(&self.get(key), params)
    }
}

/// A Java `.lang` (properties) file: `key=value` lines, `#` comments, a trailing `\` joining
/// the next line, `\n` a line break.
fn parse_lang(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let line = line.trim_start();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        let mut logical = line.trim_end_matches('\r').to_owned();
        while logical.ends_with('\\') && !logical.ends_with("\\\\") {
            logical.pop();
            match lines.next() {
                Some(next) => logical.push_str(next.trim_start().trim_end_matches('\r')),
                None => break,
            }
        }
        let Some((key, value)) = logical.split_once('=') else { continue };
        out.push((key.trim().to_owned(), unescape(value)));
    }
    out
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Java's `String.format` for the `%s` / `%d` / `%n$s` / `%%` Vivecraft's text uses.
fn format_java(text: &str, params: &[&str]) -> String {
    let mut out = String::new();
    let mut next = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut spec = String::new();
        while let Some(&d) = chars.peek() {
            spec.push(d);
            chars.next();
            if d.is_ascii_alphabetic() || d == '%' {
                break;
            }
        }
        if spec == "%" {
            out.push('%');
            continue;
        }
        let index = match spec.split_once('$') {
            Some((n, _)) => n.parse::<usize>().ok().map(|n| n.saturating_sub(1)),
            None => {
                let i = next;
                next += 1;
                Some(i)
            }
        };
        if let Some(p) = index.and_then(|i| params.get(i)) {
            out.push_str(p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vivecraft_text_reads() {
        let lang = Lang::en_us();
        assert_eq!(lang.get("vivecraft.options.screen.main.button"), "VR Settings...");
        assert_eq!(lang.get("vivecraft.options.hudlock.wrist"), "Wrist");
        assert_eq!(lang.format("vivecraft.options.teleportlimit", &["4"]), "4 Blocks");
        assert!(lang.get("vivecraft.options.HUD_LOCK_TO.tooltip").contains('\n'));
    }
}
