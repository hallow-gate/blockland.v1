// Rust is only the wrapper: it opens a WebView on ../web/index.html (packed into the app).
// No local server. The game talks to the online server over WebSocket from the page itself.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("failed to start Blockland");
}
