//! Talks to the coding agents on this machine: which models they offer and whether they are signed in.
//!
//! Each agent is asked through its own program, so new models show up without an app update.
//! No model is called, so nothing here costs the user any usage.
//!
//! [`Setup`] installs an agent and signs the user in. [`place_helper`] gives an agent the one program it may start.

mod catalog;
mod launcher;
mod models;
mod process;
mod setup;
pub mod turn;

pub use catalog::{Agents, Status};
pub use launcher::{Shell, helper_command, place_helper};
pub use models::{Model, level_models};
#[cfg(windows)]
pub use process::NO_WINDOW;
pub use process::{command, hide_window};
pub use setup::{Progress, Setup, SetupError, State, Work};
