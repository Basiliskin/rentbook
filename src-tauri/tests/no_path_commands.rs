//! g3: no command takes or returns a filesystem path.
//!
//! Reads every `#[tauri::command]` in `src/commands/*.rs` and follows each type its signature
//! names, through the structs and enums defined in `src/` and in rentbook-core, down to plain
//! values. It
//! fails when a parameter, a returned type or any field in them
//! - has a path type (`Path`, `PathBuf`, `OsStr`, `OsString`, the dialog's `FilePath`, `Url`), or
//! - is named like a path (`path`, `dir`, `folder`, ... as a word of the name), or
//! - names a type this test cannot find or does not know, so a new one must be looked at.
//!
//! Parameters Tauri fills in itself (`State`, `AppHandle`) never come from the webview and are
//! skipped. `attach_document`'s raw `Request` is checked as the `Upload` that `read_upload` makes
//! from it; `view_document`'s raw `Response` is the document's bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const PATH_TYPES: &[&str] = &[
    "Path", "PathBuf", "OsStr", "OsString", "FilePath", "Url", "Uri", "File", "DirEntry",
];

const PATH_WORDS: &[&str] = &[
    "path",
    "paths",
    "filepath",
    "dir",
    "dirs",
    "directory",
    "directories",
    "folder",
    "folders",
];

/// Types that hold only plain values, or wrap the types inside them.
const PLAIN: &[&str] = &[
    "String", "str", "bool", "char", "u8", "u16", "u32", "u64", "usize", "i8", "i16", "i32", "i64",
    "isize", "f32", "f64", "Option", "Vec", "Result", "Box",
];

/// Filled in by Tauri, not sent by the webview.
const INJECTED: &[&str] = &["State", "AppHandle"];

/// Raw IPC types, and what the webview actually exchanges through them.
const RAW: &[(&str, &str)] = &[("Request", "Upload"), ("Response", "")];

struct Command {
    name: String,
    parameters: Vec<(String, String)>,
    result: String,
}

/// Every Rust file under `dir`, by path.
fn sources_in(dir: &Path) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(sources_in(&path));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let text = fs::read_to_string(&path).unwrap();
            files.insert(path.display().to_string(), text);
        }
    }
    files
}

/// Drops `//` comments and every attribute (`#[..]`, `#![..]`), which never hold a field or a
/// parameter. Attributes are removed by matching brackets, so one spread over several lines or
/// written inline (`Period(#[from] RentPeriodError)`) goes whole; brackets inside string
/// literals in them do not count.
fn code_only(source: &str) -> String {
    let source = source
        .lines()
        .map(|line| line.split_once("//").map_or(line, |(code, _)| code))
        .collect::<Vec<_>>()
        .join("\n");
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < chars.len() {
        let attribute_open = match chars[i..] {
            ['#', '[', ..] => Some(i + 1),
            ['#', '!', '[', ..] => Some(i + 2),
            _ => None,
        };
        let Some(open) = attribute_open else {
            out.push(chars[i]);
            i += 1;
            continue;
        };
        let mut depth = 0;
        let mut j = open;
        while j < chars.len() {
            match chars[j] {
                '"' => {
                    j += 1;
                    while j < chars.len() && chars[j] != '"' {
                        if chars[j] == '\\' {
                            j += 1;
                        }
                        j += 1;
                    }
                }
                '[' => depth += 1,
                ']' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            j += 1;
        }
        assert!(j < chars.len(), "unclosed attribute");
        i = j + 1;
    }
    out
}

fn commands_in(source: &str) -> Vec<Command> {
    source
        .split("#[tauri::command")
        .skip(1)
        .map(|rest| {
            // Put the split-off attribute back, then drop it and any attribute after it
            // (`#[allow(..)]`), so only the function itself is parsed.
            let function = code_only(&format!("#[tauri::command{rest}"));
            let after_fn = &function[function.find("fn ").expect("a command fn") + 3..];
            let open = after_fn.find('(').unwrap();
            let name = after_fn[..open].trim().to_owned();
            let parameters = enclosed(&after_fn[open..], '(', ')');
            let tail = &after_fn[open + parameters.len() + 2..];
            let result = tail
                .split_once('{')
                .unwrap()
                .0
                .trim()
                .trim_start_matches("->")
                .trim()
                .to_owned();
            Command {
                name,
                parameters: split_top_level(&parameters)
                    .into_iter()
                    .filter_map(|parameter| {
                        let (name, ty) = parameter.split_once(':')?;
                        Some((binding_name(name), ty.trim().to_owned()))
                    })
                    .collect(),
                result,
            }
        })
        .collect()
}

/// The name a parameter or field binds: the last word, so `mut path` and `ref path` give `path`.
fn binding_name(text: &str) -> String {
    text.split_whitespace().last().unwrap_or("").to_owned()
}

/// Drops a leading visibility: `pub`, `pub(crate)`, `pub(super)`, `pub(in a::b)`.
fn without_visibility(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("pub") else {
        return text;
    };
    let rest = rest.trim_start();
    if rest.starts_with('(') {
        let inside = enclosed(rest, '(', ')');
        rest[inside.len() + 2..].trim_start()
    } else if text
        .as_bytes()
        .get(3)
        .is_some_and(|c| c.is_ascii_whitespace())
    {
        rest
    } else {
        // A name that only starts with "pub", such as `public_id`.
        text
    }
}

/// Splits on commas that are not inside `<>`, `()` or `[]`.
fn split_top_level(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    for c in text.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    parts.push(current);
    parts
        .into_iter()
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

fn identifiers(text: &str) -> Vec<&str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| word.starts_with(|c: char| c.is_alphabetic()))
        .collect()
}

/// The type names in a type, without lifetimes or path prefixes (`std::path::PathBuf` gives
/// `std`, `path`, `PathBuf`; the module words are not types and are skipped by the caller).
fn type_names(ty: &str) -> Vec<String> {
    let without_lifetimes: String = ty
        .split('\'')
        .enumerate()
        .map(|(i, part)| {
            if i == 0 {
                part.to_owned()
            } else {
                part.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_')
                    .to_owned()
            }
        })
        .collect();
    identifiers(&without_lifetimes)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn path_like_name(name: &str) -> bool {
    name.split('_')
        .any(|word| PATH_WORDS.contains(&word.to_ascii_lowercase().as_str()))
}

/// The body of every `struct Name` and `enum Name` in the sources: the text between its braces
/// or parentheses. A unit struct has an empty body.
fn definitions(sources: &BTreeMap<String, String>) -> BTreeMap<String, Vec<(bool, String)>> {
    let mut found: BTreeMap<String, Vec<(bool, String)>> = BTreeMap::new();
    for source in sources.values() {
        let source = code_only(source);
        for keyword in ["struct ", "enum "] {
            for (at, _) in source.match_indices(keyword) {
                let before = source[..at].chars().last();
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let rest = &source[at + keyword.len()..];
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let after = &rest[name.len()..];
                let open = after.find(['{', '(', ';']).unwrap();
                let body = match after.as_bytes()[open] {
                    b';' => String::new(),
                    b'{' => enclosed(&after[open..], '{', '}'),
                    _ => enclosed(&after[open..], '(', ')'),
                };
                found
                    .entry(name)
                    .or_default()
                    .push((keyword == "enum ", body));
            }
        }
    }
    found
}

fn enclosed(text: &str, open: char, close: char) -> String {
    let mut depth = 0;
    for (i, c) in text.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return text[1..i].to_owned();
            }
        }
    }
    panic!("unclosed {open}");
}

/// `name: Type` pairs and bare types in a struct, tuple or enum body. Enum variant names are
/// dropped: they are not types.
fn members(is_enum: bool, body: &str) -> Vec<(String, String)> {
    let mut items = Vec::new();
    let mut parts = split_top_level(body);
    if is_enum {
        parts = parts
            .into_iter()
            .flat_map(|variant| {
                let fields = variant
                    .trim_start_matches(|c: char| c.is_alphanumeric() || c == '_')
                    .trim();
                let fields = fields.split_once('=').map_or(fields, |(f, _)| f).trim();
                if fields.starts_with('{') {
                    split_top_level(&enclosed(fields, '{', '}'))
                } else if fields.starts_with('(') {
                    split_top_level(&enclosed(fields, '(', ')'))
                } else {
                    Vec::new()
                }
            })
            .collect();
    }
    for part in parts {
        let part = without_visibility(part.trim());
        match part.split_once(':') {
            Some((name, ty)) if !name.contains('<') => {
                items.push((binding_name(name), ty.trim().to_owned()))
            }
            _ => items.push((String::new(), part.trim().to_owned())),
        }
    }
    items
}

/// Every problem with the commands in `commands` (one source text per file), following types
/// through `all` (every source of the crate).
fn path_problems(
    commands: &BTreeMap<String, String>,
    all: &BTreeMap<String, String>,
) -> (usize, Vec<String>) {
    let defined = definitions(all);
    let mut problems = Vec::new();
    let mut count = 0;
    for source in commands.values() {
        for command in commands_in(source) {
            count += 1;
            let mut queue: Vec<(String, String, String)> = Vec::new();
            for (name, ty) in &command.parameters {
                let names = type_names(ty);
                if names
                    .first()
                    .is_some_and(|t| INJECTED.contains(&t.as_str()))
                {
                    continue;
                }
                queue.push((
                    format!("{} parameter", command.name),
                    name.clone(),
                    ty.clone(),
                ));
            }
            queue.push((
                format!("{} result", command.name),
                String::new(),
                command.result.clone(),
            ));
            let mut seen = BTreeSet::new();
            while let Some((place, name, ty)) = queue.pop() {
                if path_like_name(&name) {
                    problems.push(format!("{place}: `{name}` is named like a path"));
                }
                for type_name in type_names(&ty) {
                    let lower = type_name.starts_with(|c: char| c.is_lowercase());
                    if PATH_TYPES.contains(&type_name.as_str()) {
                        problems.push(format!("{place}: `{name}: {ty}` holds a path type"));
                    } else if lower || PLAIN.contains(&type_name.as_str()) {
                        // A plain value, or a module word in a qualified type name.
                    } else if let Some((_, read_as)) = RAW.iter().find(|(raw, _)| *raw == type_name)
                    {
                        if !read_as.is_empty() {
                            queue.push((place.clone(), String::new(), (*read_as).to_owned()));
                        }
                    } else if let Some(bodies) = defined.get(&type_name) {
                        if !seen.insert(type_name.clone()) {
                            continue;
                        }
                        for (is_enum, body) in bodies {
                            for (field, field_ty) in members(*is_enum, body) {
                                queue.push((format!("{place} > {type_name}"), field, field_ty));
                            }
                        }
                    } else {
                        problems.push(format!(
                            "{place}: type `{type_name}` is not defined in src/ or rentbook-core; check it holds no path and add it to this test"
                        ));
                    }
                }
            }
        }
    }
    (count, problems)
}

fn crate_sources() -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut all = sources_in(&src);
    // Command DTOs may carry domain types; rentbook-core has no IO, but its types are followed too.
    all.extend(sources_in(&src.join("../../crates/rentbook-core/src")));
    let commands = sources_in(&src.join("commands"));
    (commands, all)
}

#[test]
fn g3_no_command_takes_or_returns_a_path() {
    let (commands, all) = crate_sources();

    let (count, problems) = path_problems(&commands, &all);

    assert_eq!(count, 53, "every command is checked");
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The check above must be able to fail. Each case is a command file as someone might write it.
#[test]
fn g3_the_check_catches_a_path_in_a_parameter_a_result_or_a_nested_field() {
    let (_, crate_files) = crate_sources();
    for (case, source) in [
        (
            "a PathBuf parameter",
            "#[tauri::command]\npub async fn open(\n    file: PathBuf,\n) -> Result<(), CommandError> {\n}",
        ),
        (
            "a qualified path type",
            "#[tauri::command]\npub async fn open(file: std::path::PathBuf) -> Result<(), CommandError> {\n}",
        ),
        (
            "a String named like a path",
            "#[tauri::command]\npub async fn open(\n    target_folder: String,\n) -> Result<(), CommandError> {\n}",
        ),
        (
            "a returned path",
            "#[tauri::command]\npub async fn where_is(\n) -> Result<Option<PathBuf>, CommandError> {\n}",
        ),
        (
            "a path inside a returned DTO",
            "#[tauri::command]\npub async fn info(\n) -> Result<Vec<InfoDto>, CommandError> {\n}\n\
             #[derive(Serialize)]\npub struct InfoDto {\n    pub name: String,\n    pub inner: InnerDto,\n}\n\
             pub struct InnerDto {\n    /// where it lives\n    pub stored_at: PathBuf,\n}",
        ),
        (
            "a path in an enum variant",
            "#[tauri::command]\npub async fn info(\n) -> Result<Where, CommandError> {\n}\n\
             pub enum Where {\n    Nowhere,\n    There(FilePath),\n}",
        ),
        (
            "a string field named like a path",
            "#[tauri::command]\npub async fn info(\n) -> Result<InfoDto, CommandError> {\n}\n\
             pub struct InfoDto {\n    pub vault_dir: String,\n}",
        ),
        (
            "a type this test does not know",
            "#[tauri::command]\npub async fn info(\n) -> Result<Mystery, CommandError> {\n}",
        ),
        (
            "another attribute between the command attribute and fn",
            "#[tauri::command]\n#[allow(clippy::too_many_arguments)]\npub async fn info(\n    path: String,\n) -> Result<(), CommandError> {\n}",
        ),
        (
            "a mut parameter named like a path",
            "#[tauri::command]\npub async fn info(\n    mut path: String,\n) -> Result<(), CommandError> {\n}",
        ),
        (
            "a pub(super) field named like a path",
            "#[tauri::command]\npub async fn info(\n) -> Result<InfoDto, CommandError> {\n}\npub struct InfoDto {\n    pub(super) path: String,\n}",
        ),
        (
            "a pub(in ..) field named like a path",
            "#[tauri::command]\npub async fn info(\n) -> Result<InfoDto, CommandError> {\n}\npub struct InfoDto {\n    pub(in crate::commands) folder: String,\n}",
        ),
        (
            "a multi-line attribute before a path-named field",
            "#[tauri::command]\npub async fn info(\n) -> Result<InfoDto, CommandError> {\n}\npub struct InfoDto {\n    #[serde(\n        default\n    )]\n    pub a: String,\n    pub vault_dir: String,\n}",
        ),
        (
            "an inline attribute and brackets in an attribute string before a path",
            "#[tauri::command]\npub async fn info(\n) -> Result<Where, CommandError> {\n}\npub enum Where {\n    #[error(\"bad ] [ value\")]\n    Bad(#[from] Mystic),\n    There(PathBuf),\n}\npub struct Mystic;",
        ),
    ] {
        let commands = BTreeMap::from([("case.rs".to_owned(), source.to_owned())]);
        let mut all = crate_files.clone();
        all.insert("case.rs".to_owned(), source.to_owned());

        let (count, problems) = path_problems(&commands, &all);

        assert_eq!(count, 1, "{case}");
        assert!(!problems.is_empty(), "{case} was not caught");
    }
}
