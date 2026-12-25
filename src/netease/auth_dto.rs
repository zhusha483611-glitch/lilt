//! Small authentication DTO helpers shared by the Netease auth facade.
//!
//! Netease returns `Set-Cookie` response fields while callers send a regular
//! `Cookie` header.  Those two wire forms are not interchangeable: attributes
//! such as `Path`, `Expires`, and `HttpOnly` belong only to `Set-Cookie` and
//! must never be persisted or sent back as cookies.  Keeping the conversion in
//! one place also makes QR login and a restored session use the same rules.

/// Cookie attributes that are legal in a `Set-Cookie` field but are not cookie
/// pairs.  Netease currently sends `Path`, `Expires`, and `Max-Age`; the rest
/// are included so a proxy adding a normal attribute does not leak it into a
/// future request.
const SET_COOKIE_ATTRIBUTES: &[&str] = &[
    "domain",
    "expires",
    "httponly",
    "max-age",
    "partitioned",
    "path",
    "samesite",
    "secure",
];

fn is_set_cookie_attribute(name: &str) -> bool {
    SET_COOKIE_ATTRIBUTES
        .iter()
        .any(|attribute| attribute.eq_ignore_ascii_case(name.trim()))
}

fn upsert_cookie(cookies: &mut Vec<(String, String)>, name: &str, value: &str) {
    let name = name.trim();
    let value = value.trim();
    if name.is_empty() || is_set_cookie_attribute(name) {
        return;
    }
    if let Some(existing) = cookies.iter_mut().find(|(key, _)| key == name) {
        existing.1 = value.to_owned();
        return;
    }
    cookies.push((name.to_owned(), value.to_owned()));
}

fn serialize_cookies(cookies: Vec<(String, String)>) -> String {
    cookies
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Normalize a user/session cookie string to a request `Cookie` header.
///
/// The input may be either a normal `Cookie` header or one raw
/// `Set-Cookie` value.  Only `name=value` pairs survive; attributes are
/// intentionally discarded.  Values are split at the first `=` so base64 or
/// URL-safe values containing `=` remain intact.
pub(crate) fn normalize_cookie_header(cookie: &str) -> String {
    let mut cookies = Vec::new();
    for part in cookie.split(';') {
        let Some((name, value)) = part.trim().split_once('=') else {
            continue;
        };
        upsert_cookie(&mut cookies, name, value);
    }
    serialize_cookies(cookies)
}

/// Merge raw response `Set-Cookie` headers into an optional current session.
///
/// The response header list is a vector because HTTP permits multiple
/// `Set-Cookie` fields and forbids joining them with commas.  A repeated cookie
/// name replaces the previous value while preserving the order of first
/// appearance, producing a valid request `Cookie` header.
pub(crate) fn merge_set_cookie_headers(current: &str, headers: &[(String, String)]) -> String {
    let mut cookies = Vec::new();
    for part in current.split(';') {
        let Some((name, value)) = part.trim().split_once('=') else {
            continue;
        };
        upsert_cookie(&mut cookies, name, value);
    }
    for (header_name, header_value) in headers {
        if !header_name.eq_ignore_ascii_case("set-cookie") {
            continue;
        }
        let Some((name, value)) = header_value
            .split(';')
            .next()
            .and_then(|part| part.trim().split_once('='))
        else {
            continue;
        };
        upsert_cookie(&mut cookies, name, value);
    }
    serialize_cookies(cookies)
}

/// Return only cookies set by the response, without inheriting an existing
/// anonymous/session cookie.  QR 803 uses this form so the caller persists the
/// newly authenticated session and does not accidentally retain stale state.
pub(crate) fn response_set_cookie_header(headers: &[(String, String)]) -> String {
    merge_set_cookie_headers("", headers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_cookie_header_and_preserves_equals_in_values() {
        assert_eq!(
            normalize_cookie_header(" MUSIC_U=abc==; __csrf=token; Path=/; Secure; HttpOnly "),
            "MUSIC_U=abc==; __csrf=token"
        );
    }

    #[test]
    fn merges_multiple_set_cookie_headers_without_attributes() {
        let headers = vec![
            (
                "set-cookie".to_owned(),
                "MUSIC_U=abc==; Path=/; HttpOnly".to_owned(),
            ),
            (
                "Set-Cookie".to_owned(),
                "__csrf=token; Max-Age=3600; Secure".to_owned(),
            ),
        ];
        assert_eq!(
            response_set_cookie_header(&headers),
            "MUSIC_U=abc==; __csrf=token"
        );
    }

    #[test]
    fn response_cookie_replaces_existing_name_and_ignores_other_headers() {
        let headers = vec![
            ("content-type".to_owned(), "application/json".to_owned()),
            ("set-cookie".to_owned(), "MUSIC_U=new; Path=/".to_owned()),
        ];
        assert_eq!(
            merge_set_cookie_headers("MUSIC_U=old; MUSIC_A=keep", &headers),
            "MUSIC_U=new; MUSIC_A=keep"
        );
        assert_eq!(response_set_cookie_header(&headers), "MUSIC_U=new");
    }
}
