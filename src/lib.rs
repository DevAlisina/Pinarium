pub mod backend;
pub mod circuit;
pub mod signal;
pub mod debug;
pub mod components;
pub mod session;
pub mod transport;
pub mod events;
pub mod models;
pub mod catalog;
pub mod extension;
pub mod host;
pub mod network;
mod ffi;

pub use circuit::Circuit;
pub use session::{Session, RunState, SessionState};
pub use components::ComponentRegistry;
pub use transport::DeviceRegistry;
pub use backend::Chip;

#[cfg(feature = "avr")]
mod avr;
#[cfg(feature = "avr")]
mod avr_firmware;
