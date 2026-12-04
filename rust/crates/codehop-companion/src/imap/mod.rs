//! A minimal IMAP client for the Gmail source: response parsing, the commands it needs (including IDLE and
//! partial BODY[] sections) and BODYSTRUCTURE.

pub mod bodystructure;
pub mod client;
pub mod proto;
