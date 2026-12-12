fn vivecraft_use_look(game: &Game<'_>, hand: Hand, value: (f32, f32)) -> (f32, f32) {
    game.vivecraft_right_click_look(matches!(hand, Hand::Off))
        .unwrap_or(value)
}
