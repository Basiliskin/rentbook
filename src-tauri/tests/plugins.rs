//! Decision h24 (g8): the only Tauri plugin is tauri-plugin-dialog. No shell, fs, http,
//! localhost or any other plugin, as a dependency or registered on the builder.

use std::path::Path;

const MANIFEST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
const SRC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src");

/// Names of `tauri-plugin-*` crates the manifest depends on, in any dependency section,
/// written either as `name = ...` or as a `[...dependencies.name]` heading.
fn plugin_dependencies(manifest: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        let name = if let Some(head) = line.strip_prefix('[') {
            head.trim_end_matches(']').rsplit('.').next().unwrap_or("")
        } else {
            line.split('=').next().unwrap_or("").trim()
        };
        let name = name.trim_matches('"');
        if name.starts_with("tauri-plugin") {
            found.push(name.to_owned());
        }
    }
    found
}

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("src dir is readable") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn the_app_depends_on_exactly_one_plugin_tauri_plugin_dialog() {
    let manifest = std::fs::read_to_string(MANIFEST).expect("Cargo.toml is readable");
    assert_eq!(
        plugin_dependencies(&manifest),
        vec!["tauri-plugin-dialog".to_owned()]
    );
}

#[test]
fn exactly_one_plugin_is_registered_and_it_is_the_dialog() {
    let mut files = Vec::new();
    rust_files(Path::new(SRC), &mut files);
    let calls: Vec<(String, String)> = files
        .iter()
        .flat_map(|path| {
            let text = std::fs::read_to_string(path).expect("source is readable");
            let name = path.strip_prefix(SRC).unwrap().display().to_string();
            text.lines()
                .filter(|line| line.contains(".plugin("))
                .map(|line| (name.clone(), line.trim().to_owned()))
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(
        calls,
        vec![(
            "lib.rs".to_owned(),
            ".plugin(tauri_plugin_dialog::init())".to_owned()
        )]
    );
}

#[test]
fn the_dependency_scan_sees_every_way_a_plugin_can_be_declared() {
    let manifest = "\
[dependencies]
tauri-plugin-dialog = \"=2.9.0\"
tauri-plugin-localhost = { version = \"=2.0.0\" }

[dependencies.tauri-plugin-os]
version = \"=2.0.0\"

[target.'cfg(unix)'.dependencies]
\"tauri-plugin-notification\" = \"=2.0.0\"
";
    assert_eq!(
        plugin_dependencies(manifest),
        [
            "tauri-plugin-dialog",
            "tauri-plugin-localhost",
            "tauri-plugin-os",
            "tauri-plugin-notification"
        ]
    );
}
