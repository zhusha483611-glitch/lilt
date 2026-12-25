#[inline(never)]
pub fn classify(value: bool) -> u8 {
    if value {
        1
    } else {
        0
    }
}

#[inline(never)]
pub fn ready() -> bool {
    true
}
