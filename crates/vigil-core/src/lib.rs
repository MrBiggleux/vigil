//! Vigil's engine: measures what the computer is doing and explains it in
//! plain English. It has no UI dependency so it can be tested on its own and
//! reused (tray app, CLI, background service…).

pub mod background;
pub mod catalog;
pub mod cleanup;
pub mod control;
pub mod crashes;
pub mod disk;
pub mod format;
pub mod health;
pub mod history;
pub mod i18n;
pub mod identity;
pub mod insights;
pub mod inventory;
pub mod journal;
pub mod leaks;
pub mod model;
pub mod network;
pub mod optimizer;
mod platform;
pub mod remote;
pub mod sampler;
pub mod scripts;
pub mod service_removal;
pub mod services;
pub mod shell;
pub mod software;
pub mod thermal;
pub mod weekly;

pub use insights::InsightEngine;
pub use model::*;
pub use sampler::Sampler;

pub use platform::{own_usage, OwnUsage};
pub use sysinfo::Error;

/// Sampler + insight engine, the one object an application needs.
pub struct Monitor {
    sampler: Sampler,
    engine: InsightEngine,
}

impl Monitor {
    /// Fails only if the operating system is not supported by `sysinfo`.
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            sampler: Sampler::new()?,
            engine: InsightEngine::new(),
        })
    }

    /// Sizes of the long-lived state (caches, histories), for the `VIGIL_PERF`
    /// log: each must stay bounded however long Vigil runs.
    pub fn stats(&self) -> String {
        format!("{} · {}", self.sampler.stats(), self.engine.stats())
    }

    /// Measures, interprets, and returns a full report.
    pub fn tick(&mut self) -> Report {
        let snapshot = self.sampler.sample();
        let (insights, health) = self.engine.analyze(&snapshot);
        Report {
            snapshot,
            insights,
            health,
            background: self.engine.take_background(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Guards the JSON contract with `src/lib/types.ts`.
    #[test]
    fn report_serializes_with_the_shape_the_ui_expects() {
        let mut monitor = Monitor::new().expect("supported platform");
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        let json = serde_json::to_value(monitor.tick()).unwrap();

        for key in [
            "timestampMs",
            "uptimeSecs",
            "machine",
            "cpu",
            "memory",
            "apps",
            "insights",
            "health",
        ] {
            assert!(json.get(key).is_some(), "missing top-level key {key}");
        }
        assert!(json["memory"].get("usedByApps").is_some());
        assert!(json["health"]["status"].is_string());
        let app = &json["apps"][0];
        for key in [
            "key",
            "displayName",
            "category",
            "virtualMemory",
            "processCount",
            "summary",
            "processes",
        ] {
            assert!(app.get(key).is_some(), "missing app key {key}");
        }
    }
}
