pub(super) struct Scripted(pub(super) std::collections::VecDeque<crate::chat::Event>);

impl crate::chat::Turn for Scripted {
    fn poll_event(
        &mut self,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<crate::chat::Event> {
        self.0
            .pop_front()
            .map_or(std::task::Poll::Pending, std::task::Poll::Ready)
    }
}
