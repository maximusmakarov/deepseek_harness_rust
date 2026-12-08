//! Shell layout helpers (scroll and session grouping) kept out of main.

/// Keep the transcript pinned to the newest row unless the reader scrolled up.
pub(crate) fn scroll_messages_to_bottom() {
    let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("messages"))
    else {
        return;
    };
    let distance = element.scroll_height() - element.scroll_top() - element.client_height();
    if distance < 120 {
        element.set_scroll_top(element.scroll_height());
    }
}

pub(crate) fn session_day(created_at: &str) -> String {
    created_at.get(..10).unwrap_or("Older").to_owned()
}
