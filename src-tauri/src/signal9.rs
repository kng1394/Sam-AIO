use tauri::Webview;

pub fn shell(w: &Webview) -> Result<(), String> {
    if w.label() != "shell" {
        return Err("Chỉ dùng được từ giao diện Sam-AIO.".into());
    }
    let url = w.url().map_err(|e| e.to_string())?;
    let local = matches!(url.scheme(), "tauri" | "https")
        && matches!(url.host_str(), Some("localhost" | "tauri.localhost"));
    let dev = cfg!(debug_assertions)
        && url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.port() == Some(1426);
    if !local && !dev {
        return Err("Nguồn giao diện không hợp lệ.".into());
    }
    Ok(())
}
