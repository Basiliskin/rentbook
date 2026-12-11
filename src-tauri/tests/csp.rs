use serde_json::Value;

const CSP: &str =
    "default-src 'self'; connect-src ipc: http://ipc.localhost; img-src 'self' blob:; frame-src blob:";
const DEV_CSP: &str = "default-src 'self'; connect-src ipc: http://ipc.localhost http://localhost:5173 ws://localhost:5173; img-src 'self' blob:; frame-src blob:";

fn security() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tauri.conf.json");
    let text = std::fs::read_to_string(path).expect("tauri.conf.json is readable");
    let config: Value = serde_json::from_str(&text).expect("tauri.conf.json is JSON");
    config["app"]["security"].clone()
}

#[test]
fn csp_allows_blob_urls_only_for_images_and_frames() {
    assert_eq!(security()["csp"].as_str(), Some(CSP));
}

#[test]
fn dev_csp_adds_only_the_vite_origins_to_the_production_policy() {
    assert_eq!(security()["devCsp"].as_str(), Some(DEV_CSP));
}
