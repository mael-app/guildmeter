use prometheus_client::{metrics::info::Info, registry::Registry};

/// Builds the registry holding every metric exposed on `/metrics`.
pub fn registry() -> Registry {
    let mut registry = Registry::with_prefix("guildmeter");
    registry.register(
        "build",
        "Build information",
        Info::new([("version", env!("CARGO_PKG_VERSION"))]),
    );
    registry
}
