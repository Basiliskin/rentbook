//! Decision h24 (g8): the only Tauri plugin is tauri-plugin-dialog. No shell, fs, http,
//! localhost or any other plugin, as a dependency or registered on the builder.
//!
//! The resolved Cargo.lock is the complete check: a renamed dependency
//! (`notify = { package = "tauri-plugin-notification" }`) still appears there under its
//! real name. The manifest scan gives an earlier, more readable failure.

use std::collections::BTreeSet;
use std::path::Path;

const MANIFEST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
const LOCKFILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../Cargo.lock");
const SRC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src");

/// The value of a `package = "..."` key on this line, inline or on its own line.
fn renamed_package(line: &str) -> Option<&str> {
    let at = line.find("package")?;
    let rest = line[at + "package".len()..]
        .trim_start()
        .strip_prefix('=')?;
    let rest = rest.trim_start().strip_prefix('"')?;
    rest.split('"').next()
}

/// Names of `tauri-plugin-*` crates the manifest depends on, in any dependency section,
/// written as `name = ...`, as a `[...dependencies.name]` heading, or renamed with
/// `package = "tauri-plugin-..."` (inline or under a heading).
fn plugin_dependencies(manifest: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        let name = if let Some(package) = renamed_package(line) {
            package
        } else if let Some(head) = line.strip_prefix('[') {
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

/// Each `tauri-plugin*` package in a Cargo.lock, with the packages that depend on it.
fn locked_plugins(lockfile: &str) -> Vec<(String, BTreeSet<String>)> {
    let packages: Vec<(String, Vec<String>)> = lockfile
        .split("[[package]]")
        .skip(1)
        .map(|block| {
            let name = block
                .lines()
                .find_map(|line| line.trim().strip_prefix("name = "))
                .expect("every locked package has a name")
                .trim_matches('"')
                .to_owned();
            let deps = block
                .split("dependencies = [")
                .nth(1)
                .map(|list| {
                    list.split(']')
                        .next()
                        .unwrap_or("")
                        .lines()
                        .map(|dep| dep.trim().trim_end_matches(',').trim_matches('"'))
                        // "name version" when two versions are locked; keep the name.
                        .filter_map(|dep| dep.split(' ').next())
                        .filter(|dep| !dep.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            (name, deps)
        })
        .collect();
    packages
        .iter()
        .filter(|(name, _)| name.starts_with("tauri-plugin"))
        .map(|(plugin, _)| {
            let users = packages
                .iter()
                .filter(|(_, deps)| deps.contains(plugin))
                .map(|(name, _)| name.clone())
                .collect();
            (plugin.clone(), users)
        })
        .collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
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
fn the_lockfile_holds_only_the_dialog_plugin_and_what_it_needs() {
    let lockfile = std::fs::read_to_string(LOCKFILE).expect("Cargo.lock is readable");
    assert_eq!(
        locked_plugins(&lockfile),
        vec![
            // The plugin API crate, used by tauri's own build and by the dialog.
            (
                "tauri-plugin".to_owned(),
                set(&["tauri-plugin-dialog", "tauri-plugin-fs"])
            ),
            ("tauri-plugin-dialog".to_owned(), set(&["rentbook-app"])),
            // fs comes in only as the dialog's dependency; the app never registers it.
            ("tauri-plugin-fs".to_owned(), set(&["tauri-plugin-dialog"])),
        ]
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

[dev-dependencies]
notify = { package = \"tauri-plugin-clipboard-manager\", version = \"=2.3.3\" }

[dependencies.osinfo]
package = \"tauri-plugin-process\"
version = \"=2.3.2\"
";
    assert_eq!(
        plugin_dependencies(manifest),
        [
            "tauri-plugin-dialog",
            "tauri-plugin-localhost",
            "tauri-plugin-os",
            "tauri-plugin-notification",
            "tauri-plugin-clipboard-manager",
            "tauri-plugin-process"
        ]
    );
}

#[test]
fn the_lockfile_scan_sees_a_renamed_plugin_under_its_real_name() {
    let lockfile = r#"
[[package]]
name = "rentbook-app"
version = "0.1.0"
dependencies = [
 "tauri-plugin-dialog",
 "tauri-plugin-notification 2.3.3",
]

[[package]]
name = "tauri-plugin-dialog"
version = "2.9.0"

[[package]]
name = "tauri-plugin-notification"
version = "2.3.3"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#;
    assert_eq!(
        locked_plugins(lockfile),
        vec![
            ("tauri-plugin-dialog".to_owned(), set(&["rentbook-app"])),
            (
                "tauri-plugin-notification".to_owned(),
                set(&["rentbook-app"])
            ),
        ]
    );
}
