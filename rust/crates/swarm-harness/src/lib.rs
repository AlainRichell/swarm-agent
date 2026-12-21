//! SWARM harness: task dispatch, agent providers, sessions and the engine that
//! runs one SWARM task turn at a time for the CLI and the desktop app.

pub mod engine;
pub mod prompt;
pub mod provider;
pub mod session;
pub mod simulator;

pub use engine::{
    ContinueRequest, DispatchRequest, Harness, HarnessEvent, LogStream, Stage, StageState, TurnStart,
};
pub use provider::{HarnessConfig, ProviderKind, ProviderSpec};
pub use session::{Session, SessionState, TurnRecord, TurnStatus};
