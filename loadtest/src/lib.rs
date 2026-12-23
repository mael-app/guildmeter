mod fake;
mod guildmeter;
pub mod payload;
pub mod scenario;

pub use fake::FakeDiscord;
pub use guildmeter::{Guildmeter, scrape};

pub type Error = Box<dyn std::error::Error + Send + Sync>;
