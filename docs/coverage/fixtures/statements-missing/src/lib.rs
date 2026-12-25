#[inline(never)]
pub fn visited() -> u8 {
    let first = 1; let second = 2;
    first + second
}

#[inline(never)]
pub fn unvisited() -> u8 {
    let first = 3; let second = 4;
    first + second
}
