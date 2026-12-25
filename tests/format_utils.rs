use lilt::domain::format::{
    format_duration, format_number, format_time, get_platform_color, get_platform_name,
};

#[test]
fn time_format_keeps_flooring_and_zero_behavior() {
    assert_eq!(format_time(0.0), "0:00");
    assert_eq!(format_time(f64::NAN), "0:00");
    assert_eq!(format_time(125.9), "2:05");
}

#[test]
fn duration_format_uses_hours_and_minutes_without_seconds() {
    assert_eq!(format_duration(0.0), "0分钟");
    assert_eq!(format_duration(3599.0), "59分钟");
    assert_eq!(format_duration(3661.0), "1小时1分钟");
}

#[test]
fn number_format_uses_ten_thousand_and_hundred_million_suffixes() {
    assert_eq!(format_number(-0.0), "0");
    assert_eq!(format_number(9_999.0), "9,999");
    assert_eq!(format_number(-10_000.0), "-10,000");
    assert_eq!(format_number(10_000.0), "1.0万");
    assert_eq!(format_number(100_000_000.0), "1.0亿");
}

#[test]
fn platform_names_and_colors_keep_existing_literals_and_unknown_behavior() {
    assert_eq!(get_platform_name("netease"), "小芸音乐");
    assert_eq!(get_platform_name("local"), "本地");
    assert_eq!(get_platform_name("other"), "other");
    assert_eq!(get_platform_color("qq"), "#31c27c");
    assert_eq!(get_platform_color("other"), "#666666");
}
