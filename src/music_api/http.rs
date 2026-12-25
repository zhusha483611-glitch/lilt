use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{AppError, AppResult};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl HttpMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

impl HttpRequest {
    pub fn new(method: HttpMethod, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            query: Vec::new(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub fn get(url: impl Into<String>) -> Self {
        Self::new(HttpMethod::Get, url)
    }

    pub fn post(url: impl Into<String>) -> Self {
        Self::new(HttpMethod::Post, url)
    }

    pub fn query(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.query.push((name.into(), value.into()));
        self
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = Some(body.into());
        self
    }

    pub fn body_json<T: Serialize>(mut self, body: &T) -> AppResult<Self> {
        self.body =
            Some(serde_json::to_vec(body).map_err(|error| AppError::Parse(error.to_string()))?);
        self.headers
            .push(("content-type".to_owned(), "application/json".to_owned()));
        Ok(self)
    }

    /// Build the final URL with query parameters applied.
    pub fn final_url(&self) -> AppResult<String> {
        let mut url = url::Url::parse(&self.url)
            .map_err(|error| AppError::InvalidInput(format!("Invalid music API URL: {error}")))?;
        url.query_pairs_mut()
            .extend_pairs(self.query.iter().map(|(key, value)| (key, value)));
        Ok(url.to_string())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
}

/// Transport boundary shared by native and browser builds.
///
/// Native uses `reqwest`; WASM uses the browser `fetch` API through
/// `gloo-net` so the same provider code runs on both targets.  A CORS or
/// network rejection from the browser is reported as [`AppError::Network`],
/// while a malformed response body is [`AppError::Parse`].
#[cfg(not(target_arch = "wasm32"))]
pub async fn request(request: HttpRequest) -> AppResult<HttpResponse> {
    use reqwest::{Client, Method};

    let url = request.final_url()?;
    let method = match request.method {
        HttpMethod::Get => Method::GET,
        HttpMethod::Post => Method::POST,
        HttpMethod::Put => Method::PUT,
        HttpMethod::Patch => Method::PATCH,
        HttpMethod::Delete => Method::DELETE,
    };
    let client = Client::new();
    let mut builder = client.request(method, url.clone());
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    if let Some(body) = request.body {
        builder = builder.body(body);
    }

    let response = builder
        .send()
        .await
        .map_err(|error| AppError::Network(error.to_string()))?;
    let status = response.status();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_owned(), value.to_owned()))
        })
        .collect::<Vec<_>>();
    let body = response
        .bytes()
        .await
        .map_err(|error| AppError::Network(error.to_string()))?
        .to_vec();
    if !status.is_success() {
        return Err(AppError::Network(format!(
            "Music API request failed with HTTP {}: {}",
            status.as_u16(),
            url
        )));
    }

    Ok(HttpResponse {
        status: status.as_u16(),
        body,
        headers,
    })
}

/// Browser fetch transport.
#[cfg(target_arch = "wasm32")]
pub async fn request(request: HttpRequest) -> AppResult<HttpResponse> {
    let url = request.final_url()?;
    let builder = match request.method {
        HttpMethod::Get => gloo_net::http::Request::get(&url),
        HttpMethod::Post => gloo_net::http::Request::post(&url),
        HttpMethod::Put => gloo_net::http::Request::put(&url),
        HttpMethod::Patch => gloo_net::http::Request::patch(&url),
        HttpMethod::Delete => gloo_net::http::Request::delete(&url),
    };
    let mut builder = builder;
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    let built = if let Some(body) = request.body {
        builder.body(body).map_err(|error| {
            AppError::Network(format!("Browser HTTP request could not be built: {error}"))
        })?
    } else {
        builder.build().map_err(|error| {
            AppError::Network(format!("Browser HTTP request could not be built: {error}"))
        })?
    };
    let response = built.send().await.map_err(|error| {
        AppError::Network(format!(
            "Browser HTTP request failed (network, CORS or blocked endpoint): {error}"
        ))
    })?;
    let status = response.status();
    let headers = response.headers().entries().collect::<Vec<_>>();
    let body = response
        .binary()
        .await
        .map_err(|error| AppError::Network(error.to_string()))?;
    if !(200..300).contains(&status) {
        return Err(AppError::Network(format!(
            "Music API request failed with HTTP {status}: {url}"
        )));
    }
    Ok(HttpResponse {
        status,
        body,
        headers,
    })
}

pub async fn request_text(request: HttpRequest) -> AppResult<String> {
    let response = self::request(request).await?;
    String::from_utf8(response.body).map_err(|error| AppError::Parse(error.to_string()))
}

pub async fn request_json<T: DeserializeOwned>(request: HttpRequest) -> AppResult<T> {
    let response = self::request(request).await?;
    serde_json::from_slice(&response.body).map_err(|error| AppError::Parse(error.to_string()))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn fixture(response: &'static str, expected_request: Option<&'static str>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 1024];
            loop {
                let size = stream.read(&mut chunk).unwrap();
                if size == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..size]);
                let received = String::from_utf8_lossy(&request);
                let Some(header_end) = received.find("\r\n\r\n") else {
                    continue;
                };
                let content_length = received[..header_end]
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .and_then(|length| length.parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                if request.len() < header_end + 4 + content_length {
                    continue;
                }
                if let Some(expected) = expected_request {
                    assert!(received.starts_with(expected));
                    assert!(received.to_ascii_lowercase().contains("x-client: music"));
                    assert!(received.contains("{\"value\":7}"));
                }
                break;
            }
            stream.write_all(response.as_bytes()).unwrap();
        });
        format!("http://{address}")
    }

    #[tokio::test]
    async fn sends_method_query_headers_and_body_and_reads_json() {
        let url = fixture(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
            Some("POST /?q=a+b HTTP/1.1"),
        );
        let request = HttpRequest::new(HttpMethod::Post, url)
            .query("q", "a b")
            .header("x-client", "music")
            .body_json(&serde_json::json!({ "value": 7 }))
            .unwrap();

        let response: serde_json::Value = request_json(request).await.unwrap();
        assert_eq!(response["ok"], true);
    }

    #[tokio::test]
    async fn maps_http_error_status_to_network_error() {
        let url = fixture(
            "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            None,
        );
        let error = request_text(HttpRequest::get(url)).await.unwrap_err();

        assert!(matches!(error, AppError::Network(message) if message.contains("429")));
    }
}
