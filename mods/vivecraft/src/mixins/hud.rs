fn vivecraft_hud(game: &mut Game<'_>, batch: &mut HudBatch, size: [u32; 2]) {
    game.vivecraft_publish_screen();
    game.draw_vivecraft_radial(batch, size);
}
