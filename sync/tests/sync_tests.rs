use myriad_sync::{
    CloudSyncBackend, DirectoryMirrorBackend, GoogleDriveV3Backend, GoogleOAuthConfig,
    OAuthTokenManager, SyncCoordinator,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[tokio::test]
async fn mirror_sync_uploads_downloads_and_preserves_conflicts() {
    let base = std::env::temp_dir().join(format!("myriad_sync_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let node_a = base.join("node_a");
    let node_b = base.join("node_b");
    let cloud = base.join("cloud");

    std::fs::create_dir_all(node_a.join("schematics")).unwrap();
    std::fs::create_dir_all(node_b.join("configs")).unwrap();
    std::fs::write(node_a.join("schematics/sorter.schem"), b"SCHEM_V1").unwrap();
    std::fs::write(node_b.join("configs/bots.toml"), b"[bots]\nkyro=miner").unwrap();

    let backend = DirectoryMirrorBackend::new(&cloud);

    // Node A pushes sorter.schem
    let r1 = SyncCoordinator::sync_now(&node_a, "laptop", &backend)
        .await
        .unwrap();
    assert_eq!(r1.uploaded, vec!["schematics/sorter.schem"]);

    // Node B pulls sorter.schem and pushes bots.toml
    let r2 = SyncCoordinator::sync_now(&node_b, "vps", &backend)
        .await
        .unwrap();
    assert_eq!(r2.downloaded, vec!["schematics/sorter.schem"]);
    assert_eq!(r2.uploaded, vec!["configs/bots.toml"]);

    // Modify same file differently on both A and B after initial sync
    std::fs::write(node_b.join("schematics/sorter.schem"), b"SCHEM_VPS_EDIT").unwrap();
    let _ = SyncCoordinator::sync_now(&node_b, "vps", &backend)
        .await
        .unwrap();

    std::fs::write(node_a.join("schematics/sorter.schem"), b"SCHEM_LAPTOP_EDIT").unwrap();
    let r3 = SyncCoordinator::sync_now(&node_a, "laptop", &backend)
        .await
        .unwrap();
    assert_eq!(
        r3.conflicts,
        vec!["schematics/sorter.conflict-laptop.schem"]
    );
    assert_eq!(
        std::fs::read(node_a.join("schematics/sorter.conflict-laptop.schem")).unwrap(),
        b"SCHEM_LAPTOP_EDIT"
    );
    assert_eq!(
        std::fs::read(node_a.join("schematics/sorter.schem")).unwrap(),
        b"SCHEM_VPS_EDIT"
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn gdrive_v3_backend_talks_http_to_mock_google_drive() {
    let files: Arc<Mutex<HashMap<String, (String, Vec<u8>)>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let files_srv = Arc::clone(&files);
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let files_ref = Arc::clone(&files_srv);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65536];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                let mut parts = first_line.split_whitespace();
                let method = parts.next().unwrap_or("GET");
                let path = parts.next().unwrap_or("/");

                let (status, content_type, body): (&str, &str, Vec<u8>) =
                    if method == "GET" && path.starts_with("/drive/v3/files?") {
                        let list: Vec<serde_json::Value> = {
                            let guard = files_ref.lock().unwrap();
                            guard
                                .iter()
                                .filter(|(_, (name, _))| {
                                    // simple contains/equality matching for test
                                    let decoded = url_decode_q(path);
                                    decoded.is_empty()
                                        || decoded.contains(name.as_str())
                                        || name.contains("MyriadSync/")
                                })
                                .map(|(id, (name, bytes))| {
                                    serde_json::json!({
                                        "id": id,
                                        "name": name,
                                        "size": bytes.len().to_string()
                                    })
                                })
                                .collect()
                        };
                        let json = serde_json::json!({ "files": list }).to_string();
                        ("200 OK", "application/json", json.into_bytes())
                    } else if method == "POST" && path.starts_with("/upload/drive/v3/files") {
                        let body_idx = req.find("\r\n\r\n").unwrap_or(0) + 4;
                        let payload = &buf[body_idx..n];
                        let payload_str = String::from_utf8_lossy(payload);
                        let name = extract_json_name(&payload_str)
                            .unwrap_or_else(|| "MyriadSync/unknown".into());
                        let octets = extract_multipart_octet(&buf[body_idx..n]);
                        let id = format!("file-{}", files_ref.lock().unwrap().len() + 1);
                        files_ref.lock().unwrap().insert(id.clone(), (name, octets));
                        (
                            "200 OK",
                            "application/json",
                            serde_json::json!({ "id": id }).to_string().into_bytes(),
                        )
                    } else if method == "GET" && path.starts_with("/drive/v3/files/") {
                        let id = path
                            .trim_start_matches("/drive/v3/files/")
                            .split('?')
                            .next()
                            .unwrap_or("");
                        if let Some((_, bytes)) = files_ref.lock().unwrap().get(id).cloned() {
                            ("200 OK", "application/octet-stream", bytes)
                        } else {
                            ("404 Not Found", "text/plain", b"not found".to_vec())
                        }
                    } else {
                        ("404 Not Found", "text/plain", b"unknown".to_vec())
                    };

                let header = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });

    let oauth = OAuthTokenManager::new(GoogleOAuthConfig {
        access_token: Some("test-access-token".into()),
        ..Default::default()
    });
    let base_url = format!("http://{addr}");
    let backend = GoogleDriveV3Backend::with_custom_endpoints(
        oauth,
        "MyriadSync",
        format!("{base_url}/drive/v3"),
        format!("{base_url}/upload/drive/v3"),
    );
    backend
        .write_file("configs/test.toml", b"hello_drive=true".to_vec())
        .await
        .unwrap();
    let downloaded = backend
        .read_file("configs/test.toml")
        .await
        .unwrap()
        .expect("file must download");
    assert_eq!(downloaded, b"hello_drive=true");
    let listed = backend.list_files().await.unwrap();
    assert!(listed.iter().any(|f| f.rel_path == "configs/test.toml"));
}

fn url_decode_q(path: &str) -> String {
    path.replace("%20", " ")
        .replace("%27", "'")
        .replace("%2F", "/")
        .replace('+', " ")
}

fn extract_json_name(s: &str) -> Option<String> {
    let key = "\"name\":\"";
    let start = s.find(key)? + key.len();
    let end = start + s[start..].find('"')?;
    Some(s[start..end].to_string())
}

fn extract_multipart_octet(raw: &[u8]) -> Vec<u8> {
    let s = String::from_utf8_lossy(raw);
    if let Some(pos) = s.find("application/octet-stream\r\n\r\n") {
        let start = pos + "application/octet-stream\r\n\r\n".len();
        let tail = &raw[start..];
        if let Some(end) = tail.windows(4).position(|w| w == b"\r\n--") {
            return tail[..end].to_vec();
        }
        return tail.to_vec();
    }
    Vec::new()
}
