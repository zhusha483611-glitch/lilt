use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use lilt::backup::BackupSelectionPatch;
use lilt::backup::build::build_webdav_backup_data;
use lilt::backup::webdav::WebDavBackupService;
use lilt::local_storage::JsonDocumentStore;
use lilt::model::backup::{BackupSongRef, WebDavBackupConfig, WebDavBackupPayload};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread::JoinHandle;

static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let unique = format!(
            "{}-{}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock is after the Unix epoch")
                .as_nanos(),
            std::process::id(),
            NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(format!("sollin-webdav-service-{unique}"));
        std::fs::create_dir_all(&path).expect("create test directory");
        Self(path)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("remove test directory");
    }
}

#[test]
fn stored_config_uses_the_legacy_default_and_persists_to_webdav_config_document() {
    let directory = TestDirectory::new();
    let store = JsonDocumentStore::new(&directory.0);
    let client = reqwest::Client::new();
    let service = WebDavBackupService::new(&store, &client);

    assert_eq!(
        service.stored_config().unwrap(),
        WebDavBackupConfig {
            server_url: String::new(),
            username: String::new(),
            password: String::new(),
            remote_directory: "sollin_music_backups".to_owned(),
        }
    );

    let config = WebDavBackupConfig {
        server_url: "https://example.test/dav".to_owned(),
        username: "user".to_owned(),
        password: "secret".to_owned(),
        remote_directory: "music/backups".to_owned(),
    };
    service.save_config(&config).unwrap();
    store.flush().unwrap();

    let reloaded_store = JsonDocumentStore::new(&directory.0);
    let reloaded = WebDavBackupService::new(&reloaded_store, &client);
    assert_eq!(reloaded.stored_config().unwrap(), config);
    assert!(directory.0.join("store/webdav-config.json").is_file());
}

#[tokio::test]
async fn backup_payload_upload_list_download_parse_and_delete_use_one_remote_file() {
    let directory = TestDirectory::new();
    let store = JsonDocumentStore::new(&directory.0);
    let (server_url, server) = backup_server();
    let client = reqwest::Client::new();
    let service = WebDavBackupService::new(&store, &client);
    let config = WebDavBackupConfig {
        server_url,
        username: "user".to_owned(),
        password: "secret".to_owned(),
        remote_directory: "backup".to_owned(),
    };
    let payload = WebDavBackupPayload {
        local_favorite_song_ids: Vec::new(),
        local_playlists: Vec::new(),
        online_favorites: vec![BackupSongRef {
            source: "wy".to_owned(),
            song_id: "song-1".to_owned(),
            added_at_ms: 123.0,
            name: Some(Some("Song".to_owned())),
            artist: Some(Some("Artist".to_owned())),
            album: Some(None),
            cover: Some(None),
            duration_ms: Some(None),
        }],
        online_playlists: Vec::new(),
        settings: Vec::new(),
        netease_cookie: None,
        lx_sources: Vec::new(),
        active_lx_source_id: None,
    };
    let backup = build_webdav_backup_data(
        payload.clone(),
        Some(&BackupSelectionPatch::default()),
        "1.3.8",
        "linux",
        "2026-12-24T00:00:00.000Z",
    )
    .unwrap();

    service
        .upload_backup_data(&config, "backup.json", &backup)
        .await
        .unwrap();
    let files = service.list_backups(&config).await.unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "backup.json");

    let restored = service
        .download_backup_data(&config, &files[0])
        .await
        .unwrap();
    assert_eq!(restored.data.online_favorites, payload.online_favorites);
    assert_eq!(restored.included_items.unwrap().unwrap().len(), 4);

    service.delete_backup(&config, &files[0]).await.unwrap();
    let requests = server.join().unwrap();
    assert_eq!(
        requests
            .iter()
            .map(|request| request.split_whitespace().next().unwrap())
            .collect::<Vec<_>>(),
        ["MKCOL", "PUT", "PROPFIND", "GET", "DELETE"]
    );
}

fn backup_server() -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        let mut uploaded_backup = String::new();
        for _ in 0..5 {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_request(&mut stream);
            let method = request.split_whitespace().next().unwrap();
            let (status, body) = match method {
                "MKCOL" => (201, String::new()),
                "PUT" => {
                    uploaded_backup = request_body(&request).to_owned();
                    (201, String::new())
                }
                "PROPFIND" => (
                    207,
                    r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:"><d:response><d:href>/backup/backup.json</d:href><d:propstat><d:prop><d:getcontentlength>1</d:getcontentlength><d:resourcetype/></d:prop></d:propstat></d:response></d:multistatus>"#.to_owned(),
                ),
                "GET" => (200, uploaded_backup.clone()),
                "DELETE" => (204, String::new()),
                _ => panic!("unexpected WebDAV method: {method}"),
            };
            requests.push(request);
            let reason = match status {
                200 => "OK",
                201 => "Created",
                204 => "No Content",
                207 => "Multi-Status",
                _ => "Response",
            };
            write_response(&mut stream, status, reason, &body);
        }
        requests
    });

    (format!("http://{address}"), server)
}

fn read_request(stream: &mut TcpStream) -> String {
    let mut request = Vec::new();
    let mut buffer = [0; 2048];
    let body_length = loop {
        let read = stream.read(&mut buffer).unwrap();
        request.extend_from_slice(&buffer[..read]);
        let Some(headers_end) = request.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let headers = String::from_utf8_lossy(&request[..headers_end]).to_ascii_lowercase();
        break headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|length| length.trim().parse::<usize>().ok())
            .unwrap_or(0);
    };
    let headers_end = request
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap()
        + 4;
    while request.len() < headers_end + body_length {
        let read = stream.read(&mut buffer).unwrap();
        request.extend_from_slice(&buffer[..read]);
    }
    String::from_utf8_lossy(&request).into_owned()
}

fn request_body(request: &str) -> &str {
    request.split_once("\r\n\r\n").unwrap().1
}

fn write_response(stream: &mut TcpStream, status: u16, reason: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).unwrap();
}
