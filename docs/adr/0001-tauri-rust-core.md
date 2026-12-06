# Tauri with a Rust core, React UI

Rentbook is built on Tauri 2: all domain rules, persistence (SQLCipher), crypto and Google Drive traffic live in a Rust core, and the React/TypeScript webview only renders and calls commands. We chose this over Electron + TypeScript, which the developer knows better, because a small, locked-down-by-default shell keeps the app's network surface to one Rust HTTP client, and keeping money and key handling out of the webview fits an app whose main promise is "your data never leaves this machine except as ciphertext". Learning Rust is an accepted cost; React was picked for the UI so Rust is the only new technology.

## Consequences

- The UI must never compute balances or touch keys: it displays what the core returns. Do not "simplify" by moving logic into TypeScript.
- Tauri capabilities stay minimal (no shell, fs or http plugins in the webview).
