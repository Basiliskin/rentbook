//! scripts/check-pins.sh (decision h6) run against invented manifests in a scratch copy of the
//! repo layout: unpinned dependencies must fail however their heading is spelled, and exact pins
//! must pass.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

const PINNED_PACKAGE_JSON: &str = r#"{ "devDependencies": { "invented-tool": "1.2.3" } }"#;

/// Runs the real script in a scratch tree whose src-tauri/Cargo.toml is `manifest`; every other
/// manifest is pinned.
fn check(manifest: &str) -> Output {
    let root = TempDir::new().unwrap();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let write = |file: &str, text: &str| {
        let path = root.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "scripts/check-pins.sh",
        &fs::read_to_string(repo.join("scripts/check-pins.sh")).unwrap(),
    );
    write("Cargo.toml", "[workspace]\nmembers = []\n");
    write(
        "crates/invented/Cargo.toml",
        "[package]\nname = \"invented\"\nversion = \"0.1.0\"\n\n[dependencies]\ntime = \"=0.3.55\"\n",
    );
    write("src-tauri/Cargo.toml", manifest);
    write("package.json", PINNED_PACKAGE_JSON);
    write("ui/package.json", PINNED_PACKAGE_JSON);

    Command::new("bash")
        .arg(root.path().join("scripts/check-pins.sh"))
        .output()
        .expect("run check-pins.sh")
}

#[test]
fn unpinned_dependencies_fail_whatever_the_heading_spelling() {
    for (case, manifest, bad_line) in [
        ("plain", "[dependencies]\nserde = \"1.0\"\n", 2),
        (
            "version in a table",
            "[dependencies]\nserde = { version = \"^1\" }\n",
            2,
        ),
        (
            "spaces inside the brackets",
            "[ dependencies ]\nserde = \"1.0\"\n",
            2,
        ),
        (
            "tab and trailing comment",
            "[\tdev-dependencies ] # tests\nx = \"~1\"\n",
            2,
        ),
        (
            "double-quoted key",
            "[\"dependencies\"]\nserde = \"1.0\"\n",
            2,
        ),
        (
            "single-quoted key",
            "['build-dependencies']\nx = \"1\"\n",
            2,
        ),
        (
            "target with spaces around dots",
            "[target . 'cfg(target_os = \"macos\")' . dependencies]\nx = \"1\"\n",
            2,
        ),
        (
            "target with a dotted cfg",
            "[target.\"cfg(target_env = \\\"a.b\\\")\".dependencies]\nx = \"1\"\n",
            2,
        ),
        ("underscore dev table", "[dev_dependencies]\nx = \"1\"\n", 2),
        (
            "underscore build table under a target",
            "[target.'cfg(unix)'.build_dependencies]\nx = \"1\"\n",
            2,
        ),
        (
            "underscore single dependency",
            "[ dev_dependencies . x ]\nversion = \"^1\"\n",
            2,
        ),
        ("dotted key at the top", "dependencies.x = \"1\"\n", 1),
        (
            "dotted key under [package]",
            "[package]\nname = \"a\"\ndependencies.x = \"1\"\n",
            3,
        ),
        (
            "dotted target key under [target]",
            "[target]\n'cfg(unix)'.dependencies.x = \"1\"\n",
            2,
        ),
        (
            "dotted key under a target heading",
            "[target.'cfg(unix)']\ndev_dependencies.x = { version = \"^1\" }\n",
            2,
        ),
        (
            "dotted key under [workspace] after an array",
            "[workspace]\nmembers = [\n  \"a\",\n]\ndependencies.x = \"1\"\n",
            5,
        ),
        (
            "dotted version key",
            " dependencies . x . version = \"1\"\n",
            1,
        ),
        (
            "dotted keys with no version",
            "dependencies.x.features = [\"a\"]\n",
            1,
        ),
        (
            "a whole dependency table inline",
            "[target.'cfg(unix)']\ndependencies = { x = \"1\" }\n",
            2,
        ),
        (
            "workspace table",
            "[ workspace . dependencies ]\nx = \"1\"\n",
            2,
        ),
        (
            "single dependency with spaces",
            "[ dependencies . serde ]\nfeatures = [\"derive\"]\n",
            1,
        ),
        (
            "single dependency, quoted keys",
            "[ \"dependencies\" . 'serde' ]\nversion = \"1\"\n",
            2,
        ),
        (
            "single dependency under a spaced target",
            "[ target.'cfg(unix)' . dev-dependencies . x ]\nversion = \"1.0\"\n",
            2,
        ),
    ] {
        let output = check(manifest);

        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(!output.status.success(), "{case}: passed\n{stdout}");
        assert!(
            stdout.contains(&format!("src-tauri/Cargo.toml:{bad_line}:")),
            "{case}: wrong report\n{stdout}"
        );
    }
}

#[test]
fn exact_pins_pass_whatever_the_heading_spelling() {
    let manifest = "\
[package]
name = \"invented-app\"
version = \"0.1.0\"

[ dependencies ]
serde = { version = \"=1.0.230\", features = [\"derive\"] }
local = { path = \"../local\" }

['dev-dependencies']
tempfile = \"=3.27.0\"

[ target . 'cfg(any(unix, windows))' . dependencies ]
libc = \"=0.2.191\"

[target]
'cfg(unix)'.dependencies.rustix = \"=1.1.4\"
'cfg(windows)' . dev-dependencies . local = { path = \"../local\" }
'cfg(macos)'.dependencies.extra.version = \"=0.1.0\"
'cfg(macos)'.dependencies.extra.features = [\"a\"]

[ \"build-dependencies\" . tauri-build ]
version = \"=2.8.0\"
features = [
  \"codegen\",
]
";

    let output = check(manifest);

    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
