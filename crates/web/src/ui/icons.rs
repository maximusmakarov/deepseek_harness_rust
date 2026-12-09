//! Small inline icon set for the shell.
//!
//! The plugin runtime ships 204 React `Icon*` components; a Leptos shell cannot
//! mount those. This module carries the handful of stroke paths the shell needs
//! and keeps them independent of React and of the official brand artwork.

use leptos::prelude::*;

#[component]
pub fn Icon(name: &'static str) -> impl IntoView {
    let path = match name {
        "plus" => "M8 3v10M3 8h10",
        "folder" => "M2 4h4l1.5 2H14v7H2z",
        "settings" => "M3 5h10M3 11h10M6 3v4M10 9v4",
        "sun" => "M8 5.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5ZM8 1v2M8 13v2M1 8h2M13 8h2M3.1 3.1l1.4 1.4M11.5 11.5l1.4 1.4M3.1 12.9l1.4-1.4M11.5 4.5l1.4-1.4",
        "moon" => "M13 9.2A5.5 5.5 0 0 1 6.8 3 5.5 5.5 0 1 0 13 9.2Z",
        "plugins" => "M3 3h4v4H3zM9 3h4v4H9zM3 9h4v4H3zM9 9h4v4H9z",
        "menu" => "M2 4h12M2 8h12M2 12h12",
        "chevron-left" => "m9 4-4 4 4 4",
        "chevron-right" => "m7 4 4 4-4 4",
        "chevron-down" => "m4 6 4 4 4-4",
        "send" => "M3 8h9M9 4l4 4-4 4",
        "x" => "m4 4 8 8M12 4l-8 8",
        "search" => "M7 12a5 5 0 1 0 0-10 5 5 0 0 0 0 10ZM10.5 10.5 14 14",
        "data" => "M3 3h10v10H3zM3 6h10M6 6v7",
        "link" => "M6.5 9.5 9.5 6.5M5 11a3 3 0 0 1 0-4l2-2a3 3 0 0 1 4 0M11 5a3 3 0 0 1 0 4l-2 2a3 3 0 0 1-4 0",
        "shield" => "M8 2 13 4v4c0 3-2 5-5 6-3-1-5-3-5-6V4z",
        "code" => "m6 5-3 3 3 3M10 5l3 3-3 3",
        "help" => "M8 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8ZM6.5 6.5a1.5 1.5 0 1 1 2.2 1.3c-.5.3-.7.6-.7 1.2M8 11.5v.2",
        "network" => "M8 2v3M8 11v3M2 8h3M11 8h3M4 4l2 2M12 4l-2 2M4 12l2-2M12 12l-2-2",
        "check" => "m3 8 3 3 7-7",
        "alert" => "M8 2 14 13H2L8 2ZM8 6v3M8 11.5v.2",
        "paperclip" => "M10.5 4.5 5 10a2.5 2.5 0 0 0 3.5 3.5l6-6a4 4 0 0 0-5.7-5.7l-6 6a5.5 5.5 0 0 0 7.8 7.8l4.4-4.4",
        "queue" => "M2 4h12M2 8h12M2 12h7M12 11v4M10.5 13.5h3",
        "checklist" => "M2.5 4l1 1 2-2M2.5 9l1 1 2-2M8 4h6M8 9h6M8 13h6",
        "user" => "M8 8.5a2.75 2.75 0 1 0 0-5.5 2.75 2.75 0 0 0 0 5.5ZM2.75 13.75a5.25 5.25 0 0 1 10.5 0",
        "edit" => "M2.5 13.5h2l7-7-2-2-7 7v2ZM10.5 2.5l1.5-1.5 2 2-1.5 1.5",
        "trash" => "M3 4h10M6 4V3h4v1M4.5 4l.5 9h6l.5-9M6.5 6.5v4M9.5 6.5v4",
        "download" => "M8 2v8M4.5 6.5 8 10l3.5-3.5M3 12.5h10",
        "copy" => "M5.5 5.5h7v8h-7zM3.5 3.5h7v1M3.5 3.5v8h1",
        "chevron-up" => "M4 10l4-4 4 4",
        _ => "M8 2v12M2 8h12",
    };
    view! {
        <svg
            class="icon"
            width="16"
            height="16"
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
        >
            <path d=path></path>
        </svg>
    }
}
