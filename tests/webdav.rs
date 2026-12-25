use lilt::webdav::{
    Request, RequestMethod, WebDavBackupConfig, WebDavRemoteFile, build_headers,
    delete_webdav_backup, directory_url, download_webdav_backup, list_webdav_backups,
    normalize_config, normalize_remote_directory, normalize_server_url, parse_propfind_files,
    response_error, test_webdav_connection, upload_webdav_backup,
};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread::JoinHandle;

#[test]
fn empty_remote_directory_uses_default() {
    assert_eq!(
        normalize_remote_directory(" ").as_str(),
        "sollin_music_backups"
    );
}

#[test]
fn legacy_directory_is_migrated_and_segments_are_trimmed() {
    assert_eq!(
        normalize_remote_directory("cyrene_music_backups").as_str(),
        "sollin_music_backups"
    );
    assert_eq!(
        normalize_remote_directory(" /nested / child/ ").as_str(),
        "nested/child"
    );
}

#[test]
fn slash_only_directory_uses_default() {
    assert_eq!(
        normalize_remote_directory(" / / ").as_str(),
        "sollin_music_backups"
    );
}

#[test]
fn config_requires_trimmed_username_and_nonblank_password() {
    let config = WebDavBackupConfig {
        server_url: "https://dav.example.test".to_owned(),
        username: " user ".to_owned(),
        password: " secret ".to_owned(),
        remote_directory: String::new(),
    };

    let normalized = normalize_config(config).unwrap();

    assert_eq!(normalized.username, "user");
    assert_eq!(normalized.password, " secret ");
    assert_eq!(normalized.remote_directory.as_str(), "sollin_music_backups");
}

#[test]
fn config_rejects_missing_or_unsupported_server_urls() {
    assert_eq!(
        normalize_server_url(" ").unwrap_err().to_string(),
        "请输入 WebDAV 地址"
    );
    assert_eq!(
        normalize_server_url("ftp://dav.example.test")
            .unwrap_err()
            .to_string(),
        "WebDAV 地址必须是 http 或 https"
    );
}

#[test]
fn server_url_uses_url_normalization() {
    assert_eq!(
        normalize_server_url(" HTTPS://DAV.EXAMPLE.TEST:443/root/// ").unwrap(),
        "https://dav.example.test/root"
    );
    assert_eq!(
        normalize_server_url("https://dav.example.test/a/../root/").unwrap(),
        "https://dav.example.test/root"
    );
}

#[test]
fn directory_segments_are_encoded_without_losing_server_path() {
    let config = WebDavBackupConfig {
        server_url: "https://dav.example.test/webdav".to_owned(),
        username: "user".to_owned(),
        password: "pass".to_owned(),
        remote_directory: "back ups/夏天".to_owned(),
    };

    assert_eq!(
        directory_url(&config).unwrap(),
        "https://dav.example.test/webdav/back%20ups/%E5%A4%8F%E5%A4%A9"
    );
}

#[test]
fn propfind_parser_maps_names_and_metadata_and_skips_malformed_lengths() {
    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<d:multistatus xmlns:d="DAV:">
  <d:response><d:href>/webdav/sollin_music_backups/</d:href><d:propstat><d:prop><d:getcontentlength>0</d:getcontentlength><d:getlastmodified>Wed, 21 Oct 2015 07:28:00 GMT</d:getlastmodified><d:getetag>"folder"</d:getetag><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
  <d:response><d:href>/webdav/sollin_music_backups/my%20backup.json</d:href><d:propstat><d:prop><d:getcontentlength>145bytes</d:getcontentlength><d:getlastmodified>Wed, 21 Oct 2015 07:28:00 GMT</d:getlastmodified><d:getetag>"file"</d:getetag><d:resourcetype/></d:prop></d:propstat></d:response>
  <d:response><d:href>/webdav/sollin_music_backups/invalid.json</d:href><d:propstat><d:prop><d:getcontentlength>bad</d:getcontentlength><d:resourcetype/></d:prop></d:propstat></d:response>
</d:multistatus>"#;

    let files =
        parse_propfind_files(xml, "https://dav.example.test/webdav/sollin_music_backups").unwrap();

    assert_eq!(files.len(), 3);
    assert_eq!(files[0].name, "sollin_music_backups");
    assert!(files[0].is_directory);
    assert_eq!(files[1].name, "my backup.json");
    assert_eq!(files[1].size, 145);
    assert_eq!(
        files[1].modified_at.as_deref(),
        Some("2015-10-21T07:28:00.000Z")
    );
    assert_eq!(files[1].etag.as_deref(), Some("\"file\""));
    assert_eq!(
        files[1].url,
        "https://dav.example.test/webdav/sollin_music_backups/my%20backup.json"
    );
    assert_eq!(files[2].size, 0);
    assert_eq!(files[2].modified_at, None);
}

#[test]
fn invalid_modified_date_fails_at_xml_parse_boundary() {
    let xml = "<multistatus><response><href>/backup.json</href><getlastmodified>not a date</getlastmodified></response></multistatus>";

    assert!(parse_propfind_files(xml, "https://dav.example.test/").is_err());
}

#[test]
fn request_headers_keep_existing_auth_and_method_rules() {
    let config = WebDavBackupConfig {
        server_url: "https://dav.example.test".to_owned(),
        username: "user".to_owned(),
        password: "pass".to_owned(),
        remote_directory: "backup".to_owned(),
    };

    let headers = build_headers(&config, RequestMethod::Get, BTreeMap::new());

    assert_eq!(headers.get("Authorization").unwrap(), "Basic dXNlcjpwYXNz");
    assert_eq!(headers.get("Translate").unwrap(), "f");
    assert_eq!(headers.get("X-FORMS_BASED_AUTH_ACCEPTED").unwrap(), "f");
    assert_eq!(headers.get("Accept").unwrap(), "*/*");
}

#[test]
fn basic_auth_encodes_utf8_username_and_password() {
    let config = WebDavBackupConfig {
        server_url: "https://dav.example.test".to_owned(),
        username: "用户".to_owned(),
        password: "pass".to_owned(),
        remote_directory: "backup".to_owned(),
    };

    let headers = build_headers(&config, RequestMethod::Get, BTreeMap::new());

    assert_eq!(
        headers.get("Authorization").unwrap(),
        "Basic 55So5oi3OnBhc3M="
    );
}

#[test]
fn extra_headers_override_defaults_and_get_translate_is_forced() {
    let config = WebDavBackupConfig {
        server_url: "https://dav.example.test".to_owned(),
        username: "user".to_owned(),
        password: "pass".to_owned(),
        remote_directory: "backup".to_owned(),
    };
    let mut extra = BTreeMap::new();
    extra.insert("Accept".to_owned(), "application/xml".to_owned());
    extra.insert("Translate".to_owned(), "t".to_owned());

    let headers = build_headers(&config, RequestMethod::Get, extra);

    assert_eq!(headers.get("Accept").unwrap(), "application/xml");
    assert_eq!(headers.get("Translate").unwrap(), "f");
}

#[test]
fn successful_webdav_statuses_match_existing_operations() {
    assert_eq!(response_error("test", 207), None);
    assert_eq!(response_error("list", 404), None);
    assert_eq!(response_error("mkdir", 201), None);
    assert_eq!(response_error("mkdir", 405), None);
    assert_eq!(response_error("upload", 204), None);
    assert_eq!(response_error("upload", 201), None);
    assert_eq!(
        response_error("delete", 201).as_deref(),
        Some("删除备份失败（HTTP 201）")
    );
    assert_eq!(response_error("delete", 200), None);
}

#[test]
fn failed_webdav_statuses_keep_user_visible_errors() {
    assert_eq!(
        response_error("test", 401).as_deref(),
        Some("连接测试失败（HTTP 401）")
    );
    assert_eq!(
        response_error("mkdir", 409).as_deref(),
        Some("创建远端目录失败")
    );
    assert_eq!(
        response_error("list", 500).as_deref(),
        Some("读取备份列表失败（HTTP 500）")
    );
    assert_eq!(
        response_error("upload", 500).as_deref(),
        Some("上传备份失败（HTTP 500）")
    );
    assert_eq!(
        response_error("delete", 404).as_deref(),
        Some("删除备份失败（HTTP 404）")
    );
}

#[test]
fn request_methods_and_remote_directory_are_explicit() {
    let request = Request {
        method: RequestMethod::Propfind,
        directory: normalize_remote_directory("sollin_music_backups/nested"),
    };

    assert_eq!(request.method.as_str(), "PROPFIND");
    assert_eq!(request.directory.as_str(), "sollin_music_backups/nested");
    assert_eq!(
        request.directory.segments().collect::<Vec<_>>(),
        ["sollin_music_backups", "nested"]
    );
    assert_eq!(RequestMethod::Head.as_str(), "HEAD");
    assert_eq!(RequestMethod::Mkcol.as_str(), "MKCOL");
    assert_eq!(RequestMethod::Put.as_str(), "PUT");
    assert_eq!(RequestMethod::Delete.as_str(), "DELETE");
}

#[tokio::test]
async fn test_connection_sends_propfind_to_local_server() {
    let (server_url, server) = local_server(vec![(207, String::new())]);
    let config = config_for(server_url);
    let client = reqwest::Client::new();

    test_webdav_connection(&client, &config).await.unwrap();

    let requests = server.join().unwrap();
    assert!(requests[0].starts_with("PROPFIND / HTTP/1.1"));
    assert!(requests[0].to_ascii_lowercase().contains("depth: 0"));
}

#[tokio::test]
async fn list_returns_empty_on_404_and_sorts_json_files_after_parsing() {
    let (server_url, server) = local_server(vec![(404, String::new())]);
    let config = config_for(server_url);
    let client = reqwest::Client::new();

    assert!(
        list_webdav_backups(&client, &config)
            .await
            .unwrap()
            .is_empty()
    );
    server.join().unwrap();

    let xml = r#"<d:multistatus xmlns:d="DAV:">
      <d:response><d:href>/sollin_music_backups/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
      <d:response><d:href>/sollin_music_backups/old.json</d:href><d:propstat><d:prop><d:getlastmodified>Wed, 21 Oct 2015 07:28:00 GMT</d:getlastmodified><d:resourcetype/></d:prop></d:propstat></d:response>
      <d:response><d:href>/sollin_music_backups/new.json</d:href><d:propstat><d:prop><d:getlastmodified>Thu, 22 Oct 2015 07:28:00 GMT</d:getlastmodified><d:resourcetype/></d:prop></d:propstat></d:response>
      <d:response><d:href>/sollin_music_backups/notes.txt</d:href><d:propstat><d:prop><d:resourcetype/></d:prop></d:propstat></d:response>
    </d:multistatus>"#;
    let (server_url, server) = local_server(vec![(207, xml.to_owned())]);
    let config = config_for(server_url);
    let files = list_webdav_backups(&client, &config).await.unwrap();

    assert_eq!(
        files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
        ["new.json", "old.json"]
    );
    server.join().unwrap();
}

#[tokio::test]
async fn download_tries_all_header_profiles_in_order() {
    let (server_url, server) = local_server(vec![
        (403, String::new()),
        (403, String::new()),
        (403, String::new()),
        (200, "backup".to_owned()),
    ]);
    let config = config_for(server_url);
    let file = remote_file("backup.json");
    let client = reqwest::Client::new();

    assert_eq!(
        download_webdav_backup(&client, &config, &file)
            .await
            .unwrap(),
        "backup"
    );

    let requests = server.join().unwrap();
    assert!(
        requests[0]
            .to_ascii_lowercase()
            .contains("microsoft-webdav-miniredir/10.0.22621")
    );
    assert!(requests[1].contains("Microsoft Data Access Internet Publishing Provider DAV"));
    assert!(requests[2].contains("WebDAVFS/3.0"));
    assert!(requests[3].contains("SollinMusic-WebDAV-Backup"));
}

#[tokio::test]
async fn denied_download_reports_head_and_propfind_diagnostics() {
    let (server_url, server) = local_server(vec![
        (401, String::new()),
        (403, String::new()),
        (401, String::new()),
        (403, String::new()),
        (404, String::new()),
        (207, String::new()),
    ]);
    let config = config_for(server_url);
    let file = remote_file("backup.json");
    let client = reqwest::Client::new();

    let error = download_webdav_backup(&client, &config, &file)
        .await
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "下载备份失败（HTTP 403；诊断：HEAD=404, PROPFIND=207）"
    );
    let requests = server.join().unwrap();
    assert!(requests[4].starts_with("HEAD /sollin_music_backups/backup.json HTTP/1.1"));
    assert!(requests[5].starts_with("PROPFIND /sollin_music_backups/backup.json HTTP/1.1"));
}

#[tokio::test]
async fn delete_uses_remote_file_name_under_configured_directory() {
    let (server_url, server) = local_server(vec![(204, String::new())]);
    let config = config_for(server_url);
    let file = remote_file("backup one.json");
    let client = reqwest::Client::new();

    delete_webdav_backup(&client, &config, &file).await.unwrap();

    let requests = server.join().unwrap();
    assert!(requests[0].starts_with("DELETE /sollin_music_backups/backup%20one.json HTTP/1.1"));
}

#[tokio::test]
async fn upload_creates_directory_before_put() {
    let (server_url, server) = local_server(vec![(201, String::new()), (201, String::new())]);
    let config = config_for(server_url);
    let client = reqwest::Client::new();

    upload_webdav_backup(&client, &config, "backup.json", "{\"ok\":true}")
        .await
        .unwrap();

    let requests = server.join().unwrap();
    assert!(requests[0].starts_with("MKCOL /sollin_music_backups HTTP/1.1"));
    assert!(requests[1].starts_with("PUT /sollin_music_backups/backup.json HTTP/1.1"));
    assert!(requests[1].contains("{\"ok\":true}"));
}

fn config_for(server_url: String) -> WebDavBackupConfig {
    WebDavBackupConfig {
        server_url,
        username: "user".to_owned(),
        password: "pass".to_owned(),
        remote_directory: "sollin_music_backups".to_owned(),
    }
}

fn remote_file(name: &str) -> WebDavRemoteFile {
    WebDavRemoteFile {
        name: name.to_owned(),
        href: format!("/sollin_music_backups/{name}"),
        size: 0,
        modified_at: None,
        etag: None,
        is_directory: false,
        url: format!("http://127.0.0.1/sollin_music_backups/{name}"),
    }
}

fn local_server(responses: Vec<(u16, String)>) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for (status, body) in responses {
            let (mut stream, _) = listener.accept().unwrap();
            requests.push(read_request(&mut stream));
            let reason = match status {
                200 => "OK",
                204 => "No Content",
                207 => "Multi-Status",
                403 => "Forbidden",
                404 => "Not Found",
                _ => "Response",
            };
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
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
