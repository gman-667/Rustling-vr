fn vivecraft_vive_server(
    game: &mut Game<'_>,
    conn: u32,
    packet: &horizon_protocol::packets::play::Serverbound,
) {
    game.vivecraft_guest_packet(conn, packet);
}
