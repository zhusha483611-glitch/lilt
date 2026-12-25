use std::collections::BTreeMap;

use chrono::{DateTime, SecondsFormat};
use percent_encoding::percent_decode_str;
use quick_xml::Reader;
use quick_xml::events::Event;
use reqwest::{Client, Method, Response};
use url::Url;

use crate::error::{AppError, AppResult};
pub use crate::model::backup::WebDavBackupConfig;

pub const DEFAULT_WEBDAV_REMOTE_DIRECTORY: &str = "sollin_music_backups";
const LEGACY_REMOTE_DIRECTORY: &str = "cyrene_music_backups";
const USER_AGENT: &str = "Microsoft-WebDAV-MiniRedir/10.0.22621";
const XML_PROPFIND_BODY: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<d:propfind xmlns:d=\"DAV:\">\n  <d:prop>\n    <d:displayname />\n    <d:getcontentlength />\n    <d:getlastmodified />\n    <d:getetag />\n    <d:resourcetype />\n  </d:prop>\n</d:propfind>";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebDavRemoteFile {
    pub name: String,
    pub href: String,
    pub size: i64,
    pub modified_at: Option<String>,
    pub etag: Option<String>,
    pub is_directory: bool,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteDirectory(String);

impl RemoteDirectory {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestMethod {
    Get,
    Head,
    Propfind,
    Mkcol,
    Put,
    Delete,
}

impl RequestMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Propfind => "PROPFIND",
            Self::Mkcol => "MKCOL",
            Self::Put => "PUT",
            Self::Delete => "DELETE",
        }
    }

    fn as_reqwest_method(self) -> Method {
        Method::from_bytes(self.as_str().as_bytes()).expect("WebDAV methods are valid HTTP tokens")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: RequestMethod,
    pub directory: RemoteDirectory,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct HttpResponse {
    status: u16,
    body_text: String,
}

#[derive(Clone, Copy)]
struct DownloadHeaderProfile {
    user_agent: &'static str,
    forms_auth: bool,
}

const DOWNLOAD_HEADER_PROFILES: [DownloadHeaderProfile; 4] = [
    DownloadHeaderProfile {
        user_agent: "Microsoft-WebDAV-MiniRedir/10.0.22621",
        forms_auth: true,
    },
    DownloadHeaderProfile {
        user_agent: "Microsoft Data Access Internet Publishing Provider DAV",
        forms_auth: false,
    },
    DownloadHeaderProfile {
        user_agent: "WebDAVFS/3.0",
        forms_auth: false,
    },
    DownloadHeaderProfile {
        user_agent: "SollinMusic-WebDAV-Backup",
        forms_auth: false,
    },
];

pub fn normalize_remote_directory(value: &str) -> RemoteDirectory {
    let trimmed = value.trim();
    let migrated = if trimmed == LEGACY_REMOTE_DIRECTORY {
        DEFAULT_WEBDAV_REMOTE_DIRECTORY
    } else {
        trimmed
    };
    let segments = migrated
        .split('/')
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>();

    if segments.is_empty() {
        return RemoteDirectory(DEFAULT_WEBDAV_REMOTE_DIRECTORY.to_owned());
    }

    RemoteDirectory(segments.join("/"))
}

pub fn normalize_config(mut config: WebDavBackupConfig) -> AppResult<WebDavBackupConfig> {
    config.username = config.username.trim().to_owned();
    if config.username.is_empty() {
        return Err(AppError::InvalidInput("请输入 WebDAV 账号".to_owned()));
    }
    if config.password.trim().is_empty() {
        return Err(AppError::InvalidInput("请输入 WebDAV 密码".to_owned()));
    }

    config.server_url = normalize_server_url(&config.server_url)?;
    config.remote_directory = normalize_remote_directory(&config.remote_directory).0;
    Ok(config)
}

pub fn normalize_server_url(value: &str) -> AppResult<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput("请输入 WebDAV 地址".to_owned()));
    }

    let url = Url::parse(trimmed)
        .map_err(|_| AppError::InvalidInput("WebDAV 地址格式无效".to_owned()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::InvalidInput(
            "WebDAV 地址必须是 http 或 https".to_owned(),
        ));
    }
    let normalized = url.to_string();
    Ok(normalized.trim_end_matches('/').to_owned())
}

pub fn build_headers(
    config: &WebDavBackupConfig,
    method: RequestMethod,
    extra_headers: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::from([
        (
            "Authorization".to_owned(),
            format!(
                "Basic {}",
                encode_base64(&format!("{}:{}", config.username, config.password))
            ),
        ),
        ("Accept".to_owned(), "*/*".to_owned()),
        ("User-Agent".to_owned(), USER_AGENT.to_owned()),
        ("X-FORMS_BASED_AUTH_ACCEPTED".to_owned(), "f".to_owned()),
    ]);
    headers.extend(extra_headers);

    if matches!(method, RequestMethod::Get | RequestMethod::Head) {
        headers.insert("Translate".to_owned(), "f".to_owned());
    }

    headers
}

pub fn directory_url(config: &WebDavBackupConfig) -> AppResult<String> {
    join_url_path(
        &normalize_server_url(&config.server_url)?,
        normalize_remote_directory(&config.remote_directory).segments(),
    )
}

fn join_url_path<'a>(base_url: &str, segments: impl Iterator<Item = &'a str>) -> AppResult<String> {
    let mut url = Url::parse(base_url)
        .map_err(|error| AppError::InvalidInput(format!("WebDAV 地址格式无效：{error}")))?;
    let mut path_segments = url
        .path_segments_mut()
        .map_err(|_| AppError::InvalidInput("WebDAV 地址格式无效".to_owned()))?;
    path_segments.pop_if_empty().extend(segments);
    drop(path_segments);
    Ok(url.to_string())
}

pub fn parse_propfind_files(xml_text: &str, base_url: &str) -> AppResult<Vec<WebDavRemoteFile>> {
    let mut reader = Reader::from_str(xml_text);
    reader.config_mut().trim_text(true);
    let mut files = Vec::new();
    let mut response: Option<PropfindResponse> = None;
    let mut current_property = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) => {
                let name = String::from_utf8_lossy(element.local_name().as_ref()).into_owned();
                if name == "response" {
                    response = Some(PropfindResponse::default());
                } else if name == "collection"
                    && let Some(response) = response.as_mut()
                {
                    response.is_directory = true;
                }
                current_property = name;
            }
            Ok(Event::Empty(element)) => {
                if element.local_name().as_ref() == b"collection"
                    && let Some(response) = response.as_mut()
                {
                    response.is_directory = true;
                }
                current_property.clear();
            }
            Ok(Event::Text(text)) => {
                if let Some(response) = response.as_mut() {
                    let decoded = text.xml_content().map_err(|error| {
                        AppError::Parse(format!("解析 WebDAV XML 失败：{error}"))
                    })?;
                    let value = quick_xml::escape::unescape(&decoded)
                        .map_err(|error| AppError::Parse(format!("解析 WebDAV XML 失败：{error}")))?
                        .trim()
                        .to_owned();
                    match current_property.as_str() {
                        "href" => response.href = value,
                        "getcontentlength" => response.size = parse_integer_prefix(&value),
                        "getlastmodified" if !value.is_empty() => {
                            response.modified_at = Some(
                                DateTime::parse_from_rfc2822(&value)
                                    .map_err(|error| {
                                        AppError::Parse(format!(
                                            "解析 WebDAV 修改时间失败：{error}"
                                        ))
                                    })?
                                    .to_utc()
                                    .to_rfc3339_opts(SecondsFormat::Millis, true),
                            );
                        }
                        "getetag" if !value.is_empty() => response.etag = Some(value),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(element)) => {
                let name = element.local_name();
                if name.as_ref() == b"response"
                    && let Some(response) = response.take()
                {
                    files.push(response.into_remote_file(base_url)?);
                }
                current_property.clear();
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(error) => return Err(AppError::Parse(format!("解析 WebDAV XML 失败：{error}"))),
        }
    }

    Ok(files)
}

#[derive(Default)]
struct PropfindResponse {
    href: String,
    size: i64,
    modified_at: Option<String>,
    etag: Option<String>,
    is_directory: bool,
}

impl PropfindResponse {
    fn into_remote_file(self, base_url: &str) -> AppResult<WebDavRemoteFile> {
        let url = Url::parse(base_url)
            .and_then(|base| base.join(&self.href))
            .map_err(|error| AppError::Parse(format!("解析 WebDAV 文件地址失败：{error}")))?;
        let pathname = normalize_href_path(&self.href, base_url);
        let name = pathname
            .split('/')
            .rfind(|segment| !segment.is_empty())
            .map(decode_path_segment)
            .transpose()?
            .unwrap_or_default();

        Ok(WebDavRemoteFile {
            name,
            href: self.href,
            size: self.size,
            modified_at: self.modified_at,
            etag: self.etag,
            is_directory: self.is_directory,
            url: url.to_string(),
        })
    }
}

fn normalize_href_path(href: &str, base_url: &str) -> String {
    Url::parse(base_url)
        .and_then(|base| base.join(href))
        .ok()
        .and_then(|url| decode_path_segment(url.path()).ok())
        .map(|path| path.trim_end_matches('/').to_owned())
        .unwrap_or_else(|| href.trim_end_matches('/').to_owned())
}

fn decode_path_segment(value: &str) -> AppResult<String> {
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len()
                || !bytes[index + 1].is_ascii_hexdigit()
                || !bytes[index + 2].is_ascii_hexdigit()
            {
                return Err(AppError::Parse("WebDAV 文件地址编码无效".to_owned()));
            }
            index += 3;
            continue;
        }
        index += 1;
    }

    percent_decode_str(value)
        .decode_utf8()
        .map(|decoded| decoded.into_owned())
        .map_err(|_| AppError::Parse("WebDAV 文件地址编码无效".to_owned()))
}

fn parse_integer_prefix(value: &str) -> i64 {
    let value = value.trim_start();
    let (negative, digits) = if let Some(value) = value.strip_prefix('-') {
        (true, value)
    } else {
        (false, value.strip_prefix('+').unwrap_or(value))
    };
    let digits = digits
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>();
    let number = digits.parse::<i64>().unwrap_or(0);
    if negative { -number } else { number }
}

fn get_remote_file_url(
    config: &WebDavBackupConfig,
    name: &str,
    fallback_url: &str,
) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(fallback_url.to_owned());
    }
    let mut url = Url::parse(&directory_url(config)?)
        .map_err(|error| AppError::InvalidInput(format!("WebDAV 地址格式无效：{error}")))?;
    url.path_segments_mut()
        .map_err(|_| AppError::InvalidInput("WebDAV 地址格式无效".to_owned()))?
        .push(name);
    Ok(url.to_string())
}

pub async fn test_webdav_connection(
    client: &Client,
    config: &WebDavBackupConfig,
) -> AppResult<WebDavBackupConfig> {
    let normalized = normalize_config(config.clone())?;
    let response = request(
        client,
        &normalized,
        &normalized.server_url,
        RequestMethod::Propfind,
        BTreeMap::from([
            ("Depth".to_owned(), "0".to_owned()),
            (
                "Content-Type".to_owned(),
                "application/xml; charset=utf-8".to_owned(),
            ),
        ]),
        Some(XML_PROPFIND_BODY),
    )
    .await?;

    if let Some(error) = response_error("test", response.status) {
        return Err(AppError::Network(error));
    }
    Ok(normalized)
}

pub async fn ensure_webdav_directory(
    client: &Client,
    config: &WebDavBackupConfig,
) -> AppResult<WebDavBackupConfig> {
    let normalized = normalize_config(config.clone())?;
    let base_url = normalize_server_url(&normalized.server_url)?;
    let segments = normalize_remote_directory(&normalized.remote_directory)
        .segments()
        .map(str::to_owned)
        .collect::<Vec<_>>();

    for (index, _) in segments.iter().enumerate() {
        let url = join_url_path(&base_url, segments[..=index].iter().map(String::as_str))?;
        let response = request(
            client,
            &normalized,
            &url,
            RequestMethod::Mkcol,
            BTreeMap::new(),
            None,
        )
        .await?;
        if response.status == 201 || response.status == 405 {
            continue;
        }
        if response.status == 409 {
            return Err(AppError::Network(format!(
                "创建远端目录失败：{}",
                segments[index]
            )));
        }
        return Err(AppError::Network(format!(
            "创建远端目录失败（HTTP {}）",
            response.status
        )));
    }

    Ok(normalized)
}

pub async fn list_webdav_backups(
    client: &Client,
    config: &WebDavBackupConfig,
) -> AppResult<Vec<WebDavRemoteFile>> {
    let normalized = normalize_config(config.clone())?;
    let directory_url = directory_url(&normalized)?;
    let response = request(
        client,
        &normalized,
        &directory_url,
        RequestMethod::Propfind,
        BTreeMap::from([
            ("Depth".to_owned(), "1".to_owned()),
            (
                "Content-Type".to_owned(),
                "application/xml; charset=utf-8".to_owned(),
            ),
        ]),
        Some(XML_PROPFIND_BODY),
    )
    .await?;

    if response.status == 404 {
        return Ok(Vec::new());
    }
    if response.status != 207 {
        return Err(AppError::Network(format!(
            "读取备份列表失败（HTTP {}）",
            response.status
        )));
    }

    let current_directory_path = normalize_href_path(&directory_url, &directory_url);
    let mut files = parse_propfind_files(&response.body_text, &directory_url)?
        .into_iter()
        .filter(|file| !file.is_directory)
        .filter(|file| file.name.ends_with(".json"))
        .filter(|file| normalize_href_path(&file.href, &directory_url) != current_directory_path)
        .collect::<Vec<_>>();
    files.sort_by(|left, right| right.modified_at.cmp(&left.modified_at));
    Ok(files)
}

pub async fn upload_webdav_backup(
    client: &Client,
    config: &WebDavBackupConfig,
    file_name: &str,
    content: &str,
) -> AppResult<()> {
    let normalized = ensure_webdav_directory(client, config).await?;
    let file_url = get_remote_file_url(&normalized, file_name, "")?;
    let response = request(
        client,
        &normalized,
        &file_url,
        RequestMethod::Put,
        BTreeMap::from([(
            "Content-Type".to_owned(),
            "application/json; charset=utf-8".to_owned(),
        )]),
        Some(content),
    )
    .await?;
    if let Some(error) = response_error("upload", response.status) {
        return Err(AppError::Network(error));
    }
    Ok(())
}

pub async fn download_webdav_backup(
    client: &Client,
    config: &WebDavBackupConfig,
    file: &WebDavRemoteFile,
) -> AppResult<String> {
    let normalized = normalize_config(config.clone())?;
    let file_url = get_remote_file_url(&normalized, &file.name, &file.url)?;
    let mut last_response = None;

    for profile in DOWNLOAD_HEADER_PROFILES {
        let mut headers = BTreeMap::from([
            ("User-Agent".to_owned(), profile.user_agent.to_owned()),
            ("Translate".to_owned(), "f".to_owned()),
        ]);
        if profile.forms_auth {
            headers.insert("X-FORMS_BASED_AUTH_ACCEPTED".to_owned(), "f".to_owned());
        }
        let response = request(
            client,
            &normalized,
            &file_url,
            RequestMethod::Get,
            headers,
            None,
        )
        .await?;
        if response.status == 200 {
            return Ok(response.body_text);
        }
        last_response = Some(response);
    }

    let response = last_response.expect("at least one download profile is configured");
    if response.status == 401 || response.status == 403 {
        let diagnostics = run_access_diagnostics(client, &normalized, &file_url).await;
        let summary = if diagnostics.is_empty() {
            String::new()
        } else {
            format!("；诊断：{}", diagnostics.join(", "))
        };
        return Err(AppError::Network(format!(
            "下载备份失败（HTTP {}{}）",
            response.status, summary
        )));
    }
    Err(AppError::Network(format!(
        "下载备份失败（HTTP {}）",
        response.status
    )))
}

pub async fn delete_webdav_backup(
    client: &Client,
    config: &WebDavBackupConfig,
    file: &WebDavRemoteFile,
) -> AppResult<()> {
    let normalized = normalize_config(config.clone())?;
    let file_url = get_remote_file_url(&normalized, &file.name, &file.url)?;
    let response = request(
        client,
        &normalized,
        &file_url,
        RequestMethod::Delete,
        BTreeMap::new(),
        None,
    )
    .await?;
    if let Some(error) = response_error("delete", response.status) {
        return Err(AppError::Network(error));
    }
    Ok(())
}

async fn run_access_diagnostics(
    client: &Client,
    config: &WebDavBackupConfig,
    file_url: &str,
) -> Vec<String> {
    let diagnostics = [
        (RequestMethod::Head, BTreeMap::new(), None),
        (
            RequestMethod::Propfind,
            BTreeMap::from([
                ("Depth".to_owned(), "0".to_owned()),
                (
                    "Content-Type".to_owned(),
                    "application/xml; charset=utf-8".to_owned(),
                ),
            ]),
            Some(XML_PROPFIND_BODY),
        ),
    ];
    let mut results = Vec::new();
    for (method, headers, body) in diagnostics {
        let result = request(client, config, file_url, method, headers, body).await;
        results.push(match result {
            Ok(response) => format!("{}={}", method.as_str(), response.status),
            Err(error) => format!("{}=ERR({error})", method.as_str()),
        });
    }
    results
}

async fn request(
    client: &Client,
    config: &WebDavBackupConfig,
    url: &str,
    method: RequestMethod,
    extra_headers: BTreeMap<String, String>,
    body: Option<&str>,
) -> AppResult<HttpResponse> {
    let headers = build_headers(config, method, extra_headers);
    let mut request = client.request(method.as_reqwest_method(), url);
    for (name, value) in headers {
        request = request.header(&name, &value);
    }
    if let Some(body) = body {
        request = request.body(body.to_owned());
    }

    let response = request
        .send()
        .await
        .map_err(|error| AppError::Network(error.to_string()))?;
    read_response(response).await
}

async fn read_response(response: Response) -> AppResult<HttpResponse> {
    let status = response.status().as_u16();
    let body = response
        .bytes()
        .await
        .map_err(|error| AppError::Network(error.to_string()))?;
    let body_text = String::from_utf8_lossy(&body).into_owned();

    Ok(HttpResponse { status, body_text })
}

pub fn response_error(operation: &str, status: u16) -> Option<String> {
    let successful = match operation {
        "test" => status == 207,
        "mkdir" => matches!(status, 201 | 405),
        "list" => matches!(status, 207 | 404),
        "upload" => matches!(status, 200 | 201 | 204),
        "delete" => matches!(status, 200 | 204),
        "download" => status == 200,
        _ => false,
    };
    if successful {
        return None;
    }

    Some(match operation {
        "test" => format!("连接测试失败（HTTP {status}）"),
        "mkdir" if status == 409 => "创建远端目录失败".to_owned(),
        "mkdir" => format!("创建远端目录失败（HTTP {status}）"),
        "list" => format!("读取备份列表失败（HTTP {status}）"),
        "upload" => format!("上传备份失败（HTTP {status}）"),
        "delete" => format!("删除备份失败（HTTP {status}）"),
        "download" => format!("下载备份失败（HTTP {status}）"),
        _ => format!("WebDAV 请求失败（HTTP {status}）"),
    })
}

fn encode_base64(value: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = value.as_bytes();
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);

    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied();
        let third = chunk.get(2).copied();
        encoded.push(TABLE[(first >> 2) as usize] as char);
        encoded.push(TABLE[(((first & 0x03) << 4) | (second.unwrap_or(0) >> 4)) as usize] as char);

        if let Some(second) = second {
            encoded
                .push(TABLE[(((second & 0x0f) << 2) | (third.unwrap_or(0) >> 6)) as usize] as char);
        } else {
            encoded.push('=');
        }

        if let Some(third) = third {
            encoded.push(TABLE[(third & 0x3f) as usize] as char);
        } else {
            encoded.push('=');
        }
    }

    encoded
}
