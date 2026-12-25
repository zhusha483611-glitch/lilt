pub mod http;
pub mod kugou;
pub mod kuwo;
pub mod migu;
pub mod netease;
pub mod providers;
pub mod qq;
pub mod search;

/// Browser fetch boundary: on WASM the shared HTTP contract is implemented with
/// `fetch`, on native targets it delegates to `reqwest` so callers can share
/// one entry point in tests and services.
pub async fn fetch_browser_json(url: &str) -> crate::error::AppResult<serde_json::Value> {
    let request = http::HttpRequest::get(url);
    let response = http::request(request).await?;
    serde_json::from_slice(&response.body)
        .map_err(|error| crate::error::AppError::Parse(error.to_string()))
}
