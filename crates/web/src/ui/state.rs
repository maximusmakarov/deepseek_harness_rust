//! Shell state shared through the Leptos context.
//!
//! The slot-frame components and the chat rows read the same snapshot; one
//! `UiState` value is provided at the top of the shell.

use std::collections::BTreeMap;

use leptos::prelude::*;

use crate::ui::chat::ChatNode;
use crate::ui::slots::{ChainInstance, ClientSlot, SlotAnchor};

/// Shell state shared by slot-frame components through the Leptos context.
#[derive(Clone, Copy)]
pub(crate) struct UiState {
    pub(crate) slots: RwSignal<Vec<ClientSlot>>,
    pub(crate) token: RwSignal<String>,
    pub(crate) theme: RwSignal<String>,
    pub(crate) versions: RwSignal<BTreeMap<String, u32>>,
    /// Nested-slot anchors, keyed by the parent frame token.
    pub(crate) anchors: RwSignal<BTreeMap<String, Vec<SlotAnchor>>>,
    /// Chain election state, keyed by `<slot>|<occurrence>`.
    pub(crate) chains: RwSignal<BTreeMap<String, ChainInstance>>,
    /// Frame token -> error message for renderers whose frame crashed. A failed
    /// keyed-cell winner yields to the shell's built-in renderer (C5.2).
    pub(crate) renderer_errors: RwSignal<BTreeMap<String, String>>,
    /// Nested child frames: frame token -> (parent frame token, anchor id), so a
    /// child's measured height can be reserved in the parent's layout.
    pub(crate) nested: RwSignal<BTreeMap<String, (String, String)>>,
    /// Chat-view nodes (the conversation the shell projects for chat slots).
    pub(crate) nodes: RwSignal<Vec<ChatNode>>,
    /// Sidebar status line; the message copy action reports success there.
    pub(crate) status: RwSignal<String>,
}
