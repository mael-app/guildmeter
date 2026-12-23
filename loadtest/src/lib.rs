//! A fake Discord, and a harness that runs the real Guildmeter against it.

mod fake;
mod guildmeter;
pub mod payload;

pub use fake::FakeDiscord;
pub use guildmeter::{Guildmeter, scrape};

pub type Error = Box<dyn std::error::Error + Send + Sync>;
