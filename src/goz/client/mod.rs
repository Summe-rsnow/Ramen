//! Named Pipe IPC client and background search/watch coordinator for `gozd` v0.7.2.

mod engine;
mod pipe;
#[cfg(test)]
mod tests;
mod watch;

pub use engine::{DaemonConnectionState, EngineEvent, SearchEngine, SearchParams};
pub use pipe::{ClientError, GozClient, HelloInfo, QueryOutcome};
