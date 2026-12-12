fn vivecraft_net_receive(game: &mut Game<'_>, packet: &horizon_protocol::packets::play::Clientbound) {
    game.vivecraft_client_packet(packet);
}
