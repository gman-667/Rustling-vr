fn vivecraft_vive_aim(
    game: &Game<'_>,
    value: horizon_client::projectiles::Projectile,
) -> horizon_client::projectiles::Projectile {
    game.vivecraft_aim_projectile(value)
}
