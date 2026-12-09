fn vivecraft_arc(
    game: &Game<'_>,
    draw: &mut horizon_client::world_geometry::WorldGeometry,
    title: bool,
) {
    game.draw_vivecraft_teleport_arc(draw, title);
}
