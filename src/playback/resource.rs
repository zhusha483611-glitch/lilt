pub fn is_probably_url(value: &str) -> bool {
    let normalized = value.trim();
    if normalized.is_empty() {
        return false;
    }
    if normalized.starts_with("//") {
        return true;
    }

    let Some((scheme, _)) = normalized.split_once(':') else {
        return false;
    };
    !scheme.is_empty()
        && scheme.as_bytes()[0].is_ascii_alphabetic()
        && scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-'))
}

pub fn is_remote_http_url(value: &str) -> bool {
    let normalized = value.to_ascii_lowercase();
    normalized.starts_with("http://") || normalized.starts_with("https://")
}

pub fn to_file_url_from_local_path(file_path: Option<&str>) -> Option<String> {
    let file_path = file_path.filter(|path| !path.is_empty())?;
    if file_path
        .get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
    {
        return Some(file_path.to_owned());
    }

    let normalized = file_path.replace('\\', "/");
    let path_with_leading_slash = if normalized.starts_with('/') {
        normalized
    } else {
        format!("/{normalized}")
    };

    Some(format!("file://{}", encode_uri(&path_with_leading_slash)))
}

pub fn has_song_runtime_url(url: Option<&str>) -> bool {
    url.is_some_and(is_probably_url)
}

fn encode_uri(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b';' | b','
                    | b'/'
                    | b'?'
                    | b':'
                    | b'@'
                    | b'&'
                    | b'='
                    | b'+'
                    | b'$'
                    | b'-'
                    | b'_'
                    | b'.'
                    | b'!'
                    | b'~'
                    | b'*'
                    | b'\''
                    | b'('
                    | b')'
                    | b'#'
            )
        {
            encoded.push(byte as char);
            continue;
        }

        encoded.push('%');
        encoded.push(hex_digit(byte >> 4));
        encoded.push(hex_digit(byte & 0x0f));
    }
    encoded
}

fn hex_digit(value: u8) -> char {
    match value {
        0..=9 => (b'0' + value) as char,
        _ => (b'A' + value - 10) as char,
    }
}
