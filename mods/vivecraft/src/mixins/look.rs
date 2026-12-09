fn vivecraft_look(game: &Game<'_>, value: (f32, f32)) -> (f32, f32) {
    game.vivecraft_bow_look().unwrap_or(value)
}
