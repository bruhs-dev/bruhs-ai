//! Reopening the view the app closed on, as the web does from its URL. Each
//! detail view goes through its own opener so its fields load, and a record
//! that is gone falls back to its list.

use super::*;

impl Workspace {
    pub(super) fn reopen_view_after_start(
        &mut self,
        view: AppView,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Somewhere else was opened first, such as a smoke scene or a link.
        if self.active_view != AppView::Chat {
            return;
        }
        // Settings is a dialog on desktop, and Chat is where it starts.
        if matches!(view, AppView::Settings | AppView::Chat) {
            return;
        }
        let thread = self.task_thread_view.take();
        self.open_routed_view(view, window, cx);
        self.task_thread_view = thread.filter(
            |t| matches!(&self.active_view, AppView::Bruh { agent_id } if agent_id == &t.agent_id),
        );
    }

    /// Open `view` the way its own control does, for a `bruhs://` link or
    /// the view the app closed on.
    pub(super) fn open_routed_view(
        &mut self,
        view: AppView,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match view {
            AppView::DocumentDetail { document_id } => {
                if self
                    .knowledge_documents
                    .iter()
                    .any(|doc| doc.id == document_id)
                {
                    self.select_knowledge_document(&document_id, window, cx);
                } else {
                    self.activate_sidebar_view(AppView::Knowledge, window, cx);
                }
            }
            AppView::ClipDetail { clip_id } => {
                if self.source_clips.iter().any(|clip| clip.id == clip_id) {
                    self.select_source_clip(&clip_id, window, cx);
                } else {
                    self.activate_sidebar_view(AppView::Knowledge, window, cx);
                }
            }
            AppView::ConversationDetail { conversation_id } => {
                self.select_inbox_conversation(&conversation_id, window, cx);
            }
            AppView::MeetingNoteDetail { note_id } => {
                self.open_local_meeting_note(note_id, window, cx);
            }
            AppView::MeetingDetail { meeting_id } => self.open_meeting_detail(meeting_id, cx),
            AppView::Booking { slug } => self.open_booking_page(slug, window, cx),
            route @ (AppView::LinkedTaskThread { .. } | AppView::LinkedProjectThread { .. }) => {
                self.activate_sidebar_view(route, window, cx);
                self.refresh_linked_projects(true, cx);
            }
            AppView::Settings => self.open_settings(&OpenSettings, window, cx),
            AppView::Usage => self.open_usage_dashboard(window, cx),
            view => self.activate_sidebar_view(view, window, cx),
        }
    }
}

#[cfg(test)]
mod tests;
