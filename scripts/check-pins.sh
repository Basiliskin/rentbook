#!/usr/bin/env bash
# Fails when a dependency is not pinned exactly (decision h6: Rust deps use "=x.y.z";
# ui/package.json and package.json use exact versions). Path-only deps are fine.
set -euo pipefail
cd "$(dirname "$0")/.."

status=0

for manifest in Cargo.toml crates/*/Cargo.toml src-tauri/Cargo.toml; do
  # Two kinds of dependency section:
  #   table:  [dependencies], [dev-dependencies], [target.'cfg(..)'.dependencies], ...
  #           every key line is one dependency.
  #   single: [dependencies.serde], [dev-dependencies.x], [target.'..'.dependencies.y]
  #           one dependency whose keys follow; it needs an exact version or a path.
  awk -v file="$manifest" '
    function fail(n, msg, text) { printf "%s:%d: %s: %s\n", file, n, msg, text; bad = 1 }
    function exact(v) { return v ~ /^=[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.+-]+)?$/ }
    function close_single() {
      if (mode == "single" && !single_ok) fail(single_line, "no exact version", single_head)
      mode = ""
    }
    # A heading as TOML reads it: whitespace around keys and dots dropped, quoted keys
    # ("dependencies", '\''cfg(unix)'\'') unquoted. Dots inside quotes become "_" so they never
    # split a key. [ dependencies ], ["dependencies"] and [target . "x" . dependencies] all count.
    function key_of(text,    out, i, c, quote) {
      out = ""; quote = ""
      for (i = 1; i <= length(text); i++) {
        c = substr(text, i, 1)
        if (quote != "") {
          if (quote == "\"" && c == "\\") { i++; c = substr(text, i, 1); out = out (c == "." ? "_" : c) }
          else if (c == quote) quote = ""
          else if (c == ".") out = out "_"
          else out = out c
        } else if (c == "\"" || c == "'\''") {
          quote = c
        } else if (c !~ /[[:space:]]/) {
          out = out c
        }
      }
      return out
    }
    /^[[:space:]]*\[/ {
      close_single()
      in_array = 0
      head = $0; sub(/^[[:space:]]*\[/, "", head); sub(/\][[:space:]]*(#.*)?$/, "", head)
      head = key_of(head)
      if (head ~ /(^|\.)([a-z]+[-_])?dependencies$/) { mode = "table" }
      else if (head ~ /(^|\.)([a-z]+[-_])?dependencies\.[^.]+$/) {
        mode = "single"; single_ok = 0; single_line = NR; single_head = $0
      }
      next
    }
    mode == "" || /^[[:space:]]*(#|$)/ { next }
    # Continuation of a multi-line array such as features = [ ... ].
    in_array { if ($0 ~ /\]/) in_array = 0; next }
    {
      line = $0
      opens_array = (line ~ /=[[:space:]]*\[[^\]]*$/)
      if (mode == "single") {
        if (match(line, /^[[:space:]]*version[[:space:]]*=[[:space:]]*"[^"]*"/)) {
          v = substr(line, RSTART, RLENGTH); sub(/^[^"]*"/, "", v); sub(/"$/, "", v)
          if (exact(v)) single_ok = 1; else { fail(NR, "not pinned as =x.y.z", line); single_ok = 1 }
        } else if (line ~ /^[[:space:]]*(path[[:space:]]*=|workspace[[:space:]]*=[[:space:]]*true)/) {
          single_ok = 1
        }
        if (opens_array) in_array = 1
        next
      }
      # table mode: one dependency per key line
      v = ""
      if (match(line, /^[[:space:]]*[A-Za-z0-9_-]+[[:space:]]*=[[:space:]]*"[^"]*"/)) {
        v = substr(line, RSTART, RLENGTH); sub(/^[^"]*"/, "", v); sub(/"$/, "", v)
      } else if (match(line, /version[[:space:]]*=[[:space:]]*"[^"]*"/)) {
        v = substr(line, RSTART, RLENGTH); sub(/^[^"]*"/, "", v); sub(/"$/, "", v)
      } else if (line ~ /(path[[:space:]]*=|workspace[[:space:]]*=[[:space:]]*true)/) {
        if (opens_array) in_array = 1
        next
      } else {
        fail(NR, "no exact version", line)
        if (opens_array) in_array = 1
        next
      }
      if (!exact(v)) fail(NR, "not pinned as =x.y.z", line)
      if (opens_array) in_array = 1
    }
    END { close_single(); exit bad }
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
