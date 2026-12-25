pub fn format_time(seconds: f64) -> String {
    if seconds == 0.0 || seconds.is_nan() {
        return "0:00".to_owned();
    }

    let minutes = (seconds / 60.0).floor();
    let remaining_seconds = (seconds % 60.0).floor();
    let remaining_seconds = js_number(remaining_seconds);
    format!(
        "{}:{}",
        js_number(minutes),
        pad_start(&remaining_seconds, 2)
    )
}

pub fn format_duration(seconds: f64) -> String {
    if seconds == 0.0 || seconds.is_nan() {
        return "0分钟".to_owned();
    }

    let hours = (seconds / 3600.0).floor();
    let minutes = ((seconds % 3600.0) / 60.0).floor();
    if hours > 0.0 {
        return format!("{}小时{}分钟", js_number(hours), js_number(minutes));
    }

    format!("{}分钟", js_number(minutes))
}

pub fn format_number(number: f64) -> String {
    if number == 0.0 {
        return "0".to_owned();
    }
    if number >= 100_000_000.0 {
        return format!("{:.1}亿", number / 100_000_000.0);
    }
    if number >= 10_000.0 {
        return format!("{:.1}万", number / 10_000.0);
    }
    if !number.is_finite() {
        return js_number(number);
    }

    let fixed = format!("{number:.3}");
    let (integer, fraction) = fixed
        .split_once('.')
        .expect("fixed precision has a decimal point");
    let grouped_integer = group_digits(integer);
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        grouped_integer
    } else {
        format!("{grouped_integer}.{fraction}")
    }
}

pub fn get_platform_name(platform: &str) -> String {
    match platform {
        "netease" => "小芸音乐".to_owned(),
        "qq" => "小秋音乐".to_owned(),
        "kuwo" => "小蜗音乐".to_owned(),
        "kugou" => "小枸音乐".to_owned(),
        "migu" => "小蜜音乐".to_owned(),
        "local" => "本地".to_owned(),
        _ => platform.to_owned(),
    }
}

pub fn get_platform_color(platform: &str) -> &'static str {
    match platform {
        "netease" => "#e60026",
        "qq" => "#31c27c",
        "kuwo" => "#ff6600",
        "kugou" => "#2ca2f9",
        "migu" => "#ff5d5d",
        "local" => "#8b5cf6",
        _ => "#666666",
    }
}

fn js_number(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value == f64::INFINITY {
        return "Infinity".to_owned();
    }
    if value == f64::NEG_INFINITY {
        return "-Infinity".to_owned();
    }

    format!("{value:.0}")
}

fn pad_start(value: &str, width: usize) -> String {
    if value.len() >= width {
        return value.to_owned();
    }
    format!("{}{}", "0".repeat(width - value.len()), value)
}

fn group_digits(integer: &str) -> String {
    let digits_start = usize::from(integer.starts_with('-'));
    let digits = &integer[digits_start..];
    let mut grouped = String::with_capacity(integer.len() + integer.len() / 3);
    if digits_start != 0 {
        grouped.push('-');
    }
    for (index, digit) in digits.chars().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}
