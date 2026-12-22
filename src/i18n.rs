//! Interface translations. English text is the key; `locales/*.json` map it to each language.
//! Text without a translation stays English.
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Language {
    #[default]
    English,
    German,
    Spanish,
    French,
    Hindi,
}
impl Language {
    pub const ALL: [Self; 5] = [
        Self::English,
        Self::German,
        Self::Spanish,
        Self::French,
        Self::Hindi,
    ];
    /// Code used in settings.
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::German => "de",
            Self::Spanish => "es",
            Self::French => "fr",
            Self::Hindi => "hi",
        }
    }
    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| language.code() == code)
    }
    /// The language's own name.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::German => "Deutsch",
            Self::Spanish => "Español",
            Self::French => "Français",
            Self::Hindi => "हिन्दी",
        }
    }
    /// The language for a Windows language identifier; English when there is no translation.
    pub fn from_windows(id: u16) -> Self {
        match id & 0x3ff {
            0x07 => Self::German,
            0x0a => Self::Spanish,
            0x0c => Self::French,
            0x39 => Self::Hindi,
            _ => Self::English,
        }
    }
    fn catalog(self) -> Option<&'static HashMap<String, String>> {
        static CATALOGS: [OnceLock<HashMap<String, String>>; 4] = [const { OnceLock::new() }; 4];
        let (index, text) = match self {
            Self::English => return None,
            Self::German => (0, include_str!("../locales/de.json")),
            Self::Spanish => (1, include_str!("../locales/es.json")),
            Self::French => (2, include_str!("../locales/fr.json")),
            Self::Hindi => (3, include_str!("../locales/hi.json")),
        };
        // A test checks that every embedded file is valid.
        Some(CATALOGS[index].get_or_init(|| serde_json::from_str(text).unwrap_or_default()))
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_language(language: Language) {
    CURRENT.store(language as u8, Ordering::Relaxed);
}
pub fn language() -> Language {
    Language::ALL[usize::from(CURRENT.load(Ordering::Relaxed)) % Language::ALL.len()]
}

/// The text in the chosen language.
pub fn tr(text: &str) -> &str {
    translate(language(), text)
}
fn translate(language: Language, text: &str) -> &str {
    language
        .catalog()
        .and_then(|catalog| catalog.get(text))
        .map_or(text, String::as_str)
}

/// Replace each `{}` with the next value and `{0}`, `{1}`… with that value. Inserted values are
/// never searched for placeholders.
pub fn fill(template: &str, values: &[&dyn std::fmt::Display]) -> String {
    let mut result = String::with_capacity(template.len() + 16);
    let mut next = 0;
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let Some(length) = rest[start..].find('}') else {
            break;
        };
        result.push_str(&rest[..start]);
        let name = &rest[start + 1..start + length];
        let index = if name.is_empty() {
            next += 1;
            Some(next - 1)
        } else {
            name.parse().ok()
        };
        match index.and_then(|index: usize| values.get(index)) {
            Some(value) => result.push_str(&value.to_string()),
            None => result.push_str(&rest[start..=start + length]),
        }
        rest = &rest[start + length + 1..];
    }
    result.push_str(rest);
    result
}

/// `tr!("Added {} items", count)`: translate the text, then insert the values.
#[macro_export]
macro_rules! tr {
    ($text:literal $(, $value:expr)+ $(,)?) => {
        $crate::i18n::fill($crate::i18n::tr($text), &[$(&$value as &dyn std::fmt::Display),+])
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{adjust, effects, shortcuts};
    use std::collections::BTreeSet;

    /// Contents of every string literal in code, without tests and comments.
    fn literals(source: &str) -> Vec<(usize, String)> {
        let code = source.split("#[cfg(test)]\nmod tests").next().unwrap();
        let bytes = code.as_bytes();
        let (mut found, mut i) = (Vec::new(), 0);
        while i < bytes.len() {
            match bytes[i] {
                b'/' if bytes.get(i + 1) == Some(&b'/') => {
                    i += code[i..].find('\n').unwrap_or(code.len() - i);
                }
                b'\'' if code[i..].starts_with("'\"'") || code[i..].starts_with("'\\\"'") => i += 3,
                b'"' => {
                    let start = i + 1;
                    let mut text = String::new();
                    let mut chars = code[start..].char_indices();
                    let end = loop {
                        match chars.next() {
                            Some((at, '"')) => break start + at,
                            Some((_, '\\')) => match chars.next().map(|(_, c)| c) {
                                Some('n') => text.push('\n'),
                                Some('\n') => {
                                    let rest = chars.as_str();
                                    let skip = rest.len() - rest.trim_start().len();
                                    while chars.as_str().len() > rest.len() - skip {
                                        chars.next();
                                    }
                                }
                                Some(c) => text.push(c),
                                None => return found,
                            },
                            Some((_, c)) => text.push(c),
                            None => return found,
                        }
                    };
                    found.push((start - 1, text));
                    i = end + 1;
                }
                _ => i += 1,
            }
        }
        found
    }
    fn sources() -> Vec<(String, String)> {
        let mut folders = vec![std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src"
        ))];
        let mut files = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|kind| kind == "rs") {
                    let text = std::fs::read_to_string(&path)
                        .unwrap()
                        .replace("\r\n", "\n");
                    files.push((
                        path.file_name().unwrap().to_string_lossy().into_owned(),
                        text,
                    ));
                }
            }
        }
        files
    }
    /// Everything the interface can translate: marked text, whole sentences, and named lists.
    fn needed() -> BTreeSet<String> {
        let mut needed = BTreeSet::new();
        for (name, text) in sources() {
            // Developer tools and the startup messages of the terminal stay English.
            if [
                "i18n.rs",
                "interface_probe.rs",
                "main.rs",
                "platform.rs",
                "diagnostics.rs",
            ]
            .contains(&name.as_str())
            {
                continue;
            }
            for (at, literal) in literals(&text) {
                let before = text[..at].trim_end();
                let marked = ["tr(", "tr!("].iter().any(|mark| {
                    before.strip_suffix(mark).is_some_and(|rest| {
                        !rest.ends_with(|c: char| c.is_alphanumeric() || c == '_')
                    })
                });
                let sentence = literal.starts_with(|c: char| c.is_ascii_uppercase())
                    && literal.contains(' ')
                    && literal.ends_with(['.', '?', '…'])
                    && !literal.contains("{0}")
                    && !literal.contains("{major}")
                    && !["expect(", "format!("]
                        .iter()
                        .any(|mark| before.ends_with(mark));
                let settings = literal.contains("(schema {0})");
                if marked
                    || (sentence
                        && !settings
                        && !literal.contains("{option}")
                        && !literal.contains("(code {"))
                {
                    needed.insert(literal);
                }
            }
        }
        let lists = [
            shortcuts::Command::ALL
                .iter()
                .map(|c| c.label())
                .collect::<Vec<_>>(),
            adjust::Visual::ALL.iter().map(|v| v.label()).collect(),
            adjust::SUBTITLE_COLORS.iter().map(|c| c.1).collect(),
            adjust::SUBTITLE_ENCODINGS.iter().map(|e| e.1).collect(),
            adjust::STRENGTHS.to_vec(),
            adjust::Deinterlace::ALL.iter().map(|d| d.label()).collect(),
            effects::PRESETS.iter().map(|p| p.0).collect(),
            effects::Compressor::ALL.iter().map(|c| c.label()).collect(),
            effects::Spatial::ALL.iter().map(|c| c.label()).collect(),
            effects::Passthrough::ALL
                .iter()
                .map(|c| c.label())
                .collect(),
            effects::StereoMode::ALL.iter().map(|c| c.label()).collect(),
            // Keys named by a sign look the same everywhere.
            shortcuts::KEYS
                .iter()
                .map(|k| k.1)
                .filter(|k| k.len() > 1)
                .collect(),
            vec!["Ctrl", "Alt", "Shift"],
        ];
        needed.extend(lists.into_iter().flatten().map(str::to_owned));
        needed
    }
    fn placeholders(text: &str) -> usize {
        text.matches('{').count()
    }

    #[test]
    fn every_text_is_translated_with_the_same_placeholders() {
        let needed = needed();
        assert!(needed.len() > 300, "{}", needed.len());
        let files = [
            ("de", include_str!("../locales/de.json")),
            ("es", include_str!("../locales/es.json")),
            ("fr", include_str!("../locales/fr.json")),
            ("hi", include_str!("../locales/hi.json")),
        ];
        let mut problems = Vec::new();
        for (code, text) in files {
            let catalog: HashMap<String, String> = serde_json::from_str(text).unwrap();
            for key in &needed {
                match catalog.get(key) {
                    None => problems.push(format!("{code}: missing {key:?}")),
                    Some(value) if value.trim().is_empty() => {
                        problems.push(format!("{code}: empty {key:?}"));
                    }
                    Some(value) if placeholders(value) != placeholders(key) => {
                        problems.push(format!("{code}: placeholders differ in {key:?}"));
                    }
                    Some(_) => {}
                }
            }
            for key in catalog.keys().filter(|key| !needed.contains(*key)) {
                problems.push(format!("{code}: unused {key:?}"));
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn placeholders_can_be_reordered_and_values_are_plain_text() {
        let values: [&dyn std::fmt::Display; 2] = [&"a{}", &"b"];
        assert_eq!(fill("{} and {}", &values), "a{} and b");
        assert_eq!(fill("{1} vor {0}", &values), "b vor a{}");
        assert_eq!(fill("{} {x} {5} {", &values), "a{} {x} {5} {");
    }

    #[test]
    fn languages_are_chosen_by_code_or_windows_setting() {
        for language in Language::ALL {
            assert_eq!(Language::parse(language.code()), Some(language));
            assert!(
                language == Language::English || language.catalog().is_some_and(|c| !c.is_empty())
            );
        }
        assert_eq!(Language::parse("xx"), None);
        assert_eq!(Language::from_windows(0x0c07), Language::German);
        assert_eq!(Language::from_windows(0x0409), Language::English);
        assert_eq!(
            translate(Language::German, "Not a known text"),
            "Not a known text"
        );
        assert_eq!(translate(Language::German, "Settings"), "Einstellungen");
    }
}
