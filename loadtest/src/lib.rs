pub mod demo;
mod fake;
mod guildmeter;
pub mod payload;
mod random;
pub mod scenario;

pub use fake::FakeDiscord;
pub use guildmeter::{Guildmeter, scrape};

pub type Error = Box<dyn std::error::Error + Send + Sync>;
