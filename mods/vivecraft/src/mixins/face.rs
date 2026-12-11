fn vivecraft_face(game: &mut Game<'_>) -> ::core::ops::ControlFlow<()> {
    if game.vivecraft_face_look() {
        return ::core::ops::ControlFlow::Break(());
    }
    ::core::ops::ControlFlow::Continue(())
}
