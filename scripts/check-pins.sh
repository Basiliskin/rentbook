#!/usr/bin/env bash
# Fails when a dependency is not pinned exactly (decision h6: Rust deps use "=x.y.z";
# ui/package.json and package.json use exact versions). Path-only deps are fine.
set -euo pipefail
cd "$(dirname "$0")/.."

status=0

for manifest in Cargo.toml crates/*/Cargo.toml src-tauri/Cargo.toml; do
  awk -v file="$manifest" '
    /^\[/ { in_deps = ($0 ~ /dependencies\]$/) ; next }
    !in_deps || /^[[:space:]]*(#|$)/ { next }
    {
      line = $0
      version = ""
      if (match(line, /^[A-Za-z0-9_-]+[[:space:]]*=[[:space:]]*"[^"]*"/)) {
        version = line; sub(/^[^"]*"/, "", version); sub(/".*/, "", version)
      } else if (match(line, /version[[:space:]]*=[[:space:]]*"[^"]*"/)) {
        version = substr(line, RSTART, RLENGTH); sub(/^[^"]*"/, "", version); sub(/"$/, "", version)
      } else if (line ~ /path[[:space:]]*=/) {
        next
      } else {
        printf "%s:%d: no exact version: %s\n", file, NR, line; bad = 1; next
      }
      if (version !~ /^=[0-9]/) { printf "%s:%d: not pinned with =: %s\n", file, NR, line; bad = 1 }
    }
    END { exit bad }
  ' "$manifest" || status=1
done

for pkg in package.json ui/package.json; do
  # Every version string in (dev)dependencies must be a bare x.y.z, no ^ ~ > * or ranges.
  if node -e '
    const p = require(process.argv[1]);
    const bad = Object.entries({ ...p.dependencies, ...p.devDependencies })
      .filter(([, v]) => !/^\d+\.\d+\.\d+$/.test(v));
    bad.forEach(([n, v]) => console.log(`${process.argv[1]}: not exact: ${n} ${v}`));
    process.exit(bad.length ? 1 : 0);
  ' "./$pkg"; then :; else status=1; fi
done

[ "$status" -eq 0 ] && echo "check-pins: all dependencies pinned exactly"
exit "$status"
