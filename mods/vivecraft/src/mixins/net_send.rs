fn vivecraft_net_send(game: &Game<'_>, packet: &horizon_protocol::packets::play::Serverbound) {
    game.vivecraft_packet_sending(packet);
}
