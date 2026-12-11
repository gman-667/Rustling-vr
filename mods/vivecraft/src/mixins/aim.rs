fn vivecraft_aim(
    game: &Game<'_>,
    value: Option<([f64; 3], [f64; 3])>,
) -> Option<([f64; 3], [f64; 3])> {
    game.vivecraft_main_aim().unwrap_or(value)
}
