//! Mail sources: Gmail over IMAP IDLE, Outlook.com over Microsoft Graph.

pub mod gmail;
pub mod gmail_body;
pub mod msauth;
pub mod net;
pub mod outlook;

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::ingest::Message;

/// What a source shows in /api/status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceStatus {
    pub folder: String,
    /// Display text in the companion's language.
    pub state: String,
    pub error: Option<String>,
}

impl SourceStatus {
    pub fn new(folder: &str) -> SourceStatus {
        SourceStatus {
            folder: folder.to_string(),
            state: crate::t!("state.starting"),
            error: None,
        }
    }

    pub fn json(&self) -> Value {
        json!({ "folder": self.folder, "state": self.state, "error": self.error })
    }
}

pub type SharedStatus = Arc<Mutex<SourceStatus>>;

/// Receives every message a source reads.
pub type OnMessage = Arc<dyn Fn(Message) + Send + Sync>;

/// A running source.
pub trait Source: Send + Sync {
    /// A code field was opened: check for new mail now.
    fn nudge(&self);
    fn status(&self) -> Vec<SourceStatus>;
    /// Ends the source; nothing is handed on afterwards.
    fn stop(&self);
}
