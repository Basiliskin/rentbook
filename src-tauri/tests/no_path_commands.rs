//! g3: no command takes or returns a filesystem path.
//!
//! Reads every `#[tauri::command]` in `src/commands/*.rs` and follows each type its signature
//! names, through the structs and enums defined in `src/` and in rentbook-core, down to plain
//! values. It fails when a parameter, a returned type or any field in them
//! - has a path type (`Path`, `PathBuf`, `OsStr`, `OsString`, the dialog's `FilePath`, `Url`), or
//! - is named like a path: `path`, `dir` or `folder` anywhere in the name, ignoring case and
//!   separators (`pathname`, `filePath`, `outdir`). Both the Rust name and every name the
//!   webview sees are checked: serde's `rename`, `alias`, `rename_all` and `rename_all_fields`,
//!   and the camelCase (or the command's own `rename_all`) that Tauri gives parameters; or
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

/// Matched inside a name, lowercased with `_` and `-` removed.
const PATH_FRAGMENTS: &[&str] = &["path", "dir", "folder"];

/// Names that hold a path fragment but are not paths: (normalised name, why). Keep it narrow.
const NOT_PATHS: &[(&str, &str)] = &[];

/// Types that hold only plain values, or wrap the types inside them.
const PLAIN: &[&str] = &[
    "String", "str", "bool", "char", "u8", "u16", "u32", "u64", "usize", "i8", "i16", "i32", "i64",
    "isize", "f32", "f64", "Option", "Vec", "Result", "Box",
];

/// Filled in by Tauri, not sent by the webview.
const INJECTED: &[&str] = &["State", "AppHandle"];

/// Raw IPC types, and what the webview actually exchanges through them.
const RAW: &[(&str, &str)] = &[("Request", "Upload"), ("Response", "")];

/// Every name of one parameter or field (Rust and wire), and its type.
type Member = (Vec<String>, String);

struct Command {
    name: String,
    parameters: Vec<Member>,
    result: String,
}

struct Definition {
    is_enum: bool,
    body: String,
    body_mask: String,
    attributes: Vec<String>,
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

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The text with comments, string and char literals and attributes (`#[..]`, `#![..]`) turned
/// into spaces, byte for byte, so positions in it are positions in `text`; plus where each
/// attribute was. Attributes are matched by brackets, so one spread over several lines or
/// written inline (`Period(#[from] RentPeriodError)`) goes whole, and brackets in strings do not
/// count.
fn mask(text: &str) -> (String, Vec<(usize, usize)>) {
    let b = text.as_bytes();
    let mut out = b.to_vec();
    let mut spans = Vec::new();
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| {
        for byte in &mut out[from..to.min(b.len())] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    };
    let mut attribute: Option<(usize, i32)> = None;
    let mut i = 0;
    while i < b.len() {
        let start = i;
        let ident_before = i > 0 && is_ident(b[i - 1]);
        if b[i..].starts_with(b"//") {
            i = b[i..]
                .iter()
                .position(|&c| c == b'\n')
                .map_or(b.len(), |n| i + n);
            blank(&mut out, start, i);
            continue;
        }
        if b[i..].starts_with(b"/*") {
            i = b[i + 2..]
                .windows(2)
                .position(|w| w == b"*/")
                .map_or(b.len(), |n| i + 2 + n + 2);
            blank(&mut out, start, i);
            continue;
        }
        let hashes = if b[i] == b'r' && !ident_before {
            let n = b[i + 1..].iter().take_while(|&&c| c == b'#').count();
            (b.get(i + 1 + n) == Some(&b'"')).then_some(n)
        } else {
            None
        };
        if let Some(n) = hashes {
            let close: Vec<u8> = std::iter::once(b'"')
                .chain(std::iter::repeat_n(b'#', n))
                .collect();
            let from = i + 2 + n;
            i = b[from..]
                .windows(close.len())
                .position(|w| w == close.as_slice())
                .map_or(b.len(), |m| from + m + close.len());
            blank(&mut out, start, i);
            continue;
        }
        if b[i] == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i += 1;
            blank(&mut out, start, i);
            continue;
        }
        if b[i] == b'\'' {
            if b.get(i + 1) == Some(&b'\\') {
                i += 2;
                while i < b.len() && b[i] != b'\'' {
                    i += 1;
                }
                i += 1;
                blank(&mut out, start, i);
                continue;
            }
            let width = b
                .get(i + 1)
                .map_or(1, |&c| (c.leading_ones() as usize).max(1));
            if b.get(i + 1 + width) == Some(&b'\'') {
                i += width + 2;
                blank(&mut out, start, i);
                continue;
            }
            // A lifetime.
        }
        if attribute.is_none()
            && b[i] == b'#'
            && (b[i + 1..].starts_with(b"[") || b[i + 1..].starts_with(b"!["))
        {
            attribute = Some((i, 0));
        }
        if let Some((from, depth)) = attribute.as_mut() {
            if b[i] == b'[' {
                *depth += 1;
            } else if b[i] == b']' {
                *depth -= 1;
                if *depth == 0 {
                    spans.push((*from, i + 1));
                    blank(&mut out, *from, i + 1);
                    attribute = None;
                }
            }
        } else if b[i] >= 0x80 {
            out[i] = b' ';
        }
        i += 1;
    }
    assert!(attribute.is_none(), "unclosed attribute");
    (String::from_utf8(out).unwrap(), spans)
}

/// The text between `mask[0]` (an opening `open`) and its matching `close`, as a byte range.
fn inner(mask: &str, open: char, close: char) -> (usize, usize) {
    let mut depth = 0;
    for (i, c) in mask.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return (1, i);
            }
        }
    }
    panic!("unclosed {open}");
}

/// Byte ranges between commas that are not inside `<>`, `()`, `[]` or `{}`. Run on a mask.
fn split_ranges(mask: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut depth = 0i32;
    let mut from = 0;
    for (i, c) in mask.char_indices() {
        match c {
            '<' | '(' | '[' | '{' => depth += 1,
            '>' | ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                ranges.push((from, i));
                from = i + 1;
            }
            _ => {}
        }
    }
    ranges.push((from, mask.len()));
    ranges
        .into_iter()
        .filter(|&(s, e)| !mask[s..e].trim().is_empty())
        .collect()
}

/// The quoted values of `key` in one attribute: `key = "a"` gives `a`, and
/// `key(serialize = "a", deserialize = "b")` gives both.
fn attribute_values(attribute: &str, key: &str) -> Vec<String> {
    let mut values = Vec::new();
    let b = attribute.as_bytes();
    for (at, _) in attribute.match_indices(key) {
        let end = at + key.len();
        if (at > 0 && is_ident(b[at - 1])) || b.get(end).is_some_and(|&c| is_ident(c)) {
            continue;
        }
        let rest = attribute[end..].trim_start();
        let scope = if let Some(value) = rest.strip_prefix('=') {
            let value = value.trim_start();
            if !value.starts_with('"') {
                continue;
            }
            let close = value[1..].find('"').unwrap() + 1;
            &value[..=close]
        } else if rest.starts_with('(') {
            let (s, e) = inner(rest, '(', ')');
            &rest[s..e]
        } else {
            continue;
        };
        values.extend(scope.split('"').skip(1).step_by(2).map(str::to_owned));
    }
    values
}

/// The values of `key` in the `#[serde(..)]` attributes among `attributes`.
fn serde_values(attributes: &[String], key: &str) -> Vec<String> {
    attributes
        .iter()
        .filter(|attribute| {
            attribute
                .trim_start_matches(['#', '['])
                .trim_start()
                .starts_with("serde")
        })
        .flat_map(|attribute| attribute_values(attribute, key))
        .collect()
}

/// A snake_case Rust name as serde's `rename_all` rule writes it.
fn renamed(name: &str, rule: &str) -> String {
    let capitalised = |word: &str| {
        let mut chars = word.chars();
        chars.next().map_or(String::new(), |first| {
            first.to_ascii_uppercase().to_string() + chars.as_str()
        })
    };
    let words: Vec<&str> = name.split('_').collect();
    match rule {
        "lowercase" | "snake_case" => name.to_ascii_lowercase(),
        "UPPERCASE" | "SCREAMING_SNAKE_CASE" => name.to_ascii_uppercase(),
        "PascalCase" => words.iter().map(|w| capitalised(w)).collect(),
        "camelCase" => {
            words[0].to_owned()
                + &words[1..]
                    .iter()
                    .map(|w| capitalised(w))
                    .collect::<String>()
        }
        "kebab-case" => name.replace('_', "-"),
        "SCREAMING-KEBAB-CASE" => name.replace('_', "-").to_ascii_uppercase(),
        other => panic!("unknown rename_all rule {other}; teach this test about it"),
    }
}

/// The Rust name and every name serde gives it on the wire.
fn wire_names(rust: &str, attributes: &[String], rename_all: &[String]) -> Vec<String> {
    let mut names = vec![rust.to_owned()];
    let renames = serde_values(attributes, "rename");
    if renames.is_empty() {
        names.extend(rename_all.iter().map(|rule| renamed(rust, rule)));
    }
    names.extend(renames);
    names.extend(serde_values(attributes, "alias"));
    names
}

fn attributes_in(text: &str) -> Vec<String> {
    mask(text)
        .1
        .into_iter()
        .map(|(s, e)| text[s..e].to_owned())
        .collect()
}

fn commands_in(source: &str) -> Vec<Command> {
    source
        .split("#[tauri::command")
        .skip(1)
        .map(|rest| {
            // Put the split-off attribute back; the mask then drops it and any attribute after
            // it (`#[allow(..)]`), so only the function itself is parsed.
            let chunk = format!("#[tauri::command{rest}");
            let (function, spans) = mask(&chunk);
            let command_attribute = &chunk[spans[0].0..spans[0].1];
            // Tauri gives parameters camelCase names unless the command says otherwise.
            let rules = match attribute_values(command_attribute, "rename_all") {
                rules if rules.is_empty() => vec!["camelCase".to_owned()],
                rules => rules,
            };
            let after_fn = &function[function.find("fn ").expect("a command fn") + 3..];
            let open = after_fn.find('(').unwrap();
            let name = after_fn[..open].trim().to_owned();
            let (s, e) = inner(&after_fn[open..], '(', ')');
            let parameters = &after_fn[open + s..open + e];
            let result = after_fn[open + e + 1..]
                .split_once('{')
                .unwrap()
                .0
                .trim()
                .trim_start_matches("->")
                .trim()
                .to_owned();
            Command {
                name,
                parameters: split_ranges(parameters)
                    .into_iter()
                    .filter_map(|(s, e)| {
                        let (name, ty) = parameters[s..e].split_once(':')?;
                        let rust = binding_name(name);
                        let mut names = vec![rust.clone()];
                        names.extend(rules.iter().map(|rule| renamed(&rust, rule)));
                        Some((names, ty.trim().to_owned()))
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
        let (_, e) = inner(rest, '(', ')');
        rest[e + 1..].trim_start()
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
    let normalised: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    !NOT_PATHS.iter().any(|(name, _)| *name == normalised)
        && PATH_FRAGMENTS
            .iter()
            .any(|fragment| normalised.contains(fragment))
}

/// Every `struct Name` and `enum Name` in the sources: its body (between its braces or
/// parentheses; empty for a unit struct), the body's mask, and the attributes written on it.
fn definitions(sources: &BTreeMap<String, String>) -> BTreeMap<String, Vec<Definition>> {
    let mut found: BTreeMap<String, Vec<Definition>> = BTreeMap::new();
    for source in sources.values() {
        let (masked, spans) = mask(source);
        for keyword in ["struct ", "enum "] {
            for (at, _) in masked.match_indices(keyword) {
                if at > 0 && is_ident(masked.as_bytes()[at - 1]) {
                    continue;
                }
                let rest = &masked[at + keyword.len()..];
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let after = at + keyword.len() + name.len();
                let open = after + masked[after..].find(['{', '(', ';']).unwrap();
                let (s, e) = match masked.as_bytes()[open] {
                    b';' => (open, open),
                    b'{' => inner(&masked[open..], '{', '}'),
                    _ => inner(&masked[open..], '(', ')'),
                };
                let (s, e) = if s == e {
                    (open, open)
                } else {
                    (open + s, open + e)
                };
                // The attributes just before the keyword, past any visibility.
                let mut attributes = Vec::new();
                let mut cursor = at;
                for &(from, to) in spans.iter().rev().filter(|(_, to)| *to <= at) {
                    let gap = masked[to..cursor].trim();
                    if !(gap.is_empty() || gap.starts_with("pub") && !gap.contains([';', '{', '}']))
                    {
                        break;
                    }
                    attributes.push(source[from..to].to_owned());
                    cursor = from;
                }
                found.entry(name).or_default().push(Definition {
                    is_enum: keyword == "enum ",
                    body: source[s..e].to_owned(),
                    body_mask: masked[s..e].to_owned(),
                    attributes,
                });
            }
        }
    }
    found
}

/// The fields of a struct, tuple or enum body, with their names and types. Enum variant names
/// are not fields: the fields of each variant are read instead, under `rename_all_fields`.
fn members(
    body: &str,
    mask: &str,
    is_enum: bool,
    rename_all: &[String],
    rename_all_fields: &[String],
) -> Vec<Member> {
    let mut items = Vec::new();
    for (s, e) in split_ranges(mask) {
        let (text, code) = (&body[s..e], &mask[s..e]);
        if is_enum {
            let Some(open) = code.find(['{', '(']) else {
                continue;
            };
            let close = if &code[open..=open] == "{" { '}' } else { ')' };
            let (is, ie) = inner(&code[open..], code[open..].chars().next().unwrap(), close);
            let range = open + is..open + ie;
            items.extend(members(
                &text[range.clone()],
                &code[range],
                false,
                rename_all_fields,
                &[],
            ));
            continue;
        }
        let field = without_visibility(code.trim());
        match field.split_once(':') {
            Some((name, ty)) if !name.contains('<') && !name.trim().is_empty() => {
                let names = wire_names(&binding_name(name), &attributes_in(text), rename_all);
                items.push((names, ty.trim().to_owned()));
            }
            _ => items.push((Vec::new(), field.trim().to_owned())),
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
            let mut queue: Vec<(String, Vec<String>, String)> = Vec::new();
            for (names, ty) in &command.parameters {
                if type_names(ty)
                    .first()
                    .is_some_and(|t| INJECTED.contains(&t.as_str()))
                {
                    continue;
                }
                queue.push((
                    format!("{} parameter", command.name),
                    names.clone(),
                    ty.clone(),
                ));
            }
            queue.push((
                format!("{} result", command.name),
                Vec::new(),
                command.result.clone(),
            ));
            let mut seen = BTreeSet::new();
            while let Some((place, names, ty)) = queue.pop() {
                for name in names.iter().filter(|name| path_like_name(name)) {
                    problems.push(format!("{place}: `{name}` is named like a path"));
                }
                for type_name in type_names(&ty) {
                    let lower = type_name.starts_with(|c: char| c.is_lowercase());
                    if PATH_TYPES.contains(&type_name.as_str()) {
                        problems.push(format!("{place}: `{names:?}: {ty}` holds a path type"));
                    } else if lower || PLAIN.contains(&type_name.as_str()) {
                        // A plain value, or a module word in a qualified type name.
                    } else if let Some((_, read_as)) = RAW.iter().find(|(raw, _)| *raw == type_name)
                    {
                        if !read_as.is_empty() {
                            queue.push((place.clone(), Vec::new(), (*read_as).to_owned()));
                        }
                    } else if let Some(bodies) = defined.get(&type_name) {
                        if !seen.insert(type_name.clone()) {
                            continue;
                        }
                        for definition in bodies {
                            let attributes = &definition.attributes;
                            for (field_names, field_ty) in members(
                                &definition.body,
                                &definition.body_mask,
                                definition.is_enum,
                                &serde_values(attributes, "rename_all"),
                                &serde_values(attributes, "rename_all_fields"),
                            ) {
                                queue.push((
                                    format!("{place} > {type_name}"),
                                    field_names,
                                    field_ty,
                                ));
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

    assert_eq!(count, 79, "every command is checked");
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn wire_names_follow_serde_and_tauri() {
    let attributes = ["#[serde(rename_all = \"camelCase\")]".to_owned()];
    assert_eq!(
        serde_values(&attributes, "rename_all"),
        vec!["camelCase".to_owned()]
    );
    assert_eq!(renamed("entity_id", "camelCase"), "entityId");
    assert_eq!(renamed("entity_id", "kebab-case"), "entity-id");
    assert_eq!(renamed("entity_id", "PascalCase"), "EntityId");
    assert_eq!(
        wire_names(
            "a",
            &[
                "#[serde(rename(serialize = \"b\", deserialize = \"c\"), alias = \"d\")]"
                    .to_owned()
            ],
            &["camelCase".to_owned()],
        ),
        vec!["a", "b", "c", "d"]
    );
    // A real DTO: the field the webview reads as `entityId`.
    let (_, all) = crate_sources();
    let defined = definitions(&all);
    let change = &defined["LinkChangeInput"][0];
    let fields = members(
        &change.body,
        &change.body_mask,
        false,
        &serde_values(&change.attributes, "rename_all"),
        &[],
    );
    assert!(
        fields
            .iter()
            .any(|(names, _)| names == &vec!["entity_id".to_owned(), "entityId".to_owned()]),
        "{fields:?}"
    );
}

/// The check above must be able to fail. Each case is a command file as someone might write it,
/// with a piece of the problem the check must report.
#[test]
fn g3_the_check_catches_a_path_in_a_parameter_a_result_or_a_nested_field() {
    let (_, crate_files) = crate_sources();
    for (case, source, expected) in [
        (
            "a PathBuf parameter",
            "#[tauri::command]\npub async fn open(\n    file: PathBuf,\n) -> Result<(), CommandError> {\n}",
            "holds a path type",
        ),
        (
            "a qualified path type",
            "#[tauri::command]\npub async fn open(file: std::path::PathBuf) -> Result<(), CommandError> {\n}",
            "holds a path type",
        ),
        (
            "a String named like a path",
            "#[tauri::command]\npub async fn open(\n    target_folder: String,\n) -> Result<(), CommandError> {\n}",
            "`target_folder` is named like a path",
        ),
        (
            "a returned path",
            "#[tauri::command]\npub async fn where_is(\n) -> Result<Option<PathBuf>, CommandError> {\n}",
            "holds a path type",
        ),
        (
            "a path inside a returned DTO",
            "#[tauri::command]\npub async fn info(\n) -> Result<Vec<InfoDto>, CommandError> {\n}\n\
             #[derive(Serialize)]\npub struct InfoDto {\n    pub name: String,\n    pub inner: InnerDto,\n}\n\
             pub struct InnerDto {\n    /// where it lives\n    pub stored_at: PathBuf,\n}",
            "holds a path type",
        ),
        (
            "a path in an enum variant",
            "#[tauri::command]\npub async fn info(\n) -> Result<Where, CommandError> {\n}\n\
             pub enum Where {\n    Nowhere,\n    There(FilePath),\n}",
            "holds a path type",
        ),
        (
            "a string field named like a path",
            "#[tauri::command]\npub async fn info(\n) -> Result<InfoDto, CommandError> {\n}\n\
             pub struct InfoDto {\n    pub vault_dir: String,\n}",
            "`vault_dir` is named like a path",
        ),
        (
            "a type this test does not know",
            "#[tauri::command]\npub async fn info(\n) -> Result<Mystery, CommandError> {\n}",
            "type `Mystery` is not defined",
        ),
        (
            "another attribute between the command attribute and fn",
            "#[tauri::command]\n#[allow(clippy::too_many_arguments)]\npub async fn info(\n    path: String,\n) -> Result<(), CommandError> {\n}",
            "`path` is named like a path",
        ),
        (
            "a mut parameter named like a path",
            "#[tauri::command]\npub async fn info(\n    mut path: String,\n) -> Result<(), CommandError> {\n}",
            "`path` is named like a path",
        ),
        (
            "a pub(super) field named like a path",
            "#[tauri::command]\npub async fn info(\n) -> Result<InfoDto, CommandError> {\n}\npub struct InfoDto {\n    pub(super) path: String,\n}",
            "`path` is named like a path",
        ),
        (
            "a pub(in ..) field named like a path",
            "#[tauri::command]\npub async fn info(\n) -> Result<InfoDto, CommandError> {\n}\npub struct InfoDto {\n    pub(in crate::commands) folder: String,\n}",
            "`folder` is named like a path",
        ),
        (
            "a multi-line attribute before a path-named field",
            "#[tauri::command]\npub async fn info(\n) -> Result<InfoDto, CommandError> {\n}\npub struct InfoDto {\n    #[serde(\n        default\n    )]\n    pub a: String,\n    pub vault_dir: String,\n}",
            "`vault_dir` is named like a path",
        ),
        (
            "an inline attribute and brackets in an attribute string before a path",
            "#[tauri::command]\npub async fn info(\n) -> Result<Where, CommandError> {\n}\npub enum Where {\n    #[error(\"bad ] [ value\")]\n    Bad(#[from] Mystic),\n    There(PathBuf),\n}\npub struct Mystic;",
            "holds a path type",
        ),
        (
            "a path word inside a parameter name",
            "#[tauri::command]\npub async fn info(\n    pathname: String,\n) -> Result<(), CommandError> {\n}",
            "`pathname` is named like a path",
        ),
        (
            "a path word inside a field name",
            "#[tauri::command]\npub async fn info(\n) -> Result<InfoDto, CommandError> {\n}\npub struct InfoDto {\n    pub outdir: String,\n}",
            "`outdir` is named like a path",
        ),
        (
            "the camelCase name Tauri gives a parameter",
            "#[tauri::command]\npub async fn info(\n    file_path: String,\n) -> Result<(), CommandError> {\n}",
            "`filePath` is named like a path",
        ),
        (
            "a command's own rename_all",
            "#[tauri::command(rename_all = \"kebab-case\")]\npub async fn info(\n    out_dir: String,\n) -> Result<(), CommandError> {\n}",
            "`out-dir` is named like a path",
        ),
        (
            "a serde rename to a path name",
            "#[tauri::command]\npub async fn info(\n) -> Result<InfoDto, CommandError> {\n}\npub struct InfoDto {\n    #[serde(rename = \"filePath\")]\n    pub location: String,\n}",
            "`filePath` is named like a path",
        ),
        (
            "a serde rename for one direction only",
            "#[tauri::command]\npub async fn info(\n    input: InfoInput,\n) -> Result<(), CommandError> {\n}\npub struct InfoInput {\n    #[serde(rename(serialize = \"source\", deserialize = \"srcDir\"))]\n    pub source: String,\n}",
            "`srcDir` is named like a path",
        ),
        (
            "a serde alias",
            "#[tauri::command]\npub async fn info(\n    input: InfoInput,\n) -> Result<(), CommandError> {\n}\npub struct InfoInput {\n    #[serde(default, alias = \"Pathname\")]\n    pub name: String,\n}",
            "`Pathname` is named like a path",
        ),
        (
            "a struct's rename_all",
            "#[tauri::command]\npub async fn info(\n) -> Result<InfoDto, CommandError> {\n}\n#[derive(Serialize)]\n#[serde(rename_all = \"camelCase\")]\npub struct InfoDto {\n    pub file_path: String,\n}",
            "`filePath` is named like a path",
        ),
        (
            "an enum's rename_all_fields",
            "#[tauri::command]\npub async fn info(\n) -> Result<Saved, CommandError> {\n}\n#[serde(tag = \"kind\", rename_all_fields = \"camelCase\")]\npub enum Saved {\n    Done { save_dir: String },\n    Cancelled,\n}",
            "`saveDir` is named like a path",
        ),
    ] {
        let commands = BTreeMap::from([("case.rs".to_owned(), source.to_owned())]);
        let mut all = crate_files.clone();
        all.insert("case.rs".to_owned(), source.to_owned());

        let (count, problems) = path_problems(&commands, &all);

        assert_eq!(count, 1, "{case}");
        assert!(
            problems.iter().any(|problem| problem.contains(expected)),
            "{case} was not caught as {expected:?}: {problems:#?}"
        );
    }
}
