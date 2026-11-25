//! Temperatures on the Overview: vigil-app reads the sensors on its own
//! thread; the page is refilled when a reading arrives.

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use vigil_app::Ctx;
use vigil_core::thermal::{self, Level, Reading};
use vigil_core::tr;

use crate::mock;
use crate::{AppWindow, TempRow, Thermal};

fn ss(s: impl Into<SharedString>) -> SharedString {
    s.into()
}

fn level(l: Level) -> i32 {
    match l {
        Level::Cool => 0,
        Level::Warm => 1,
        Level::Hot => 2,
    }
}

fn degrees(c: f32) -> String {
    format!("{c:.0}\u{a0}°C")
}

/// Fills the card from a reading.
pub fn show(ui: &AppWindow, r: &Reading) {
    let report = thermal::assess(r);
    let page = ui.global::<Thermal>();
    page.set_ready(true);
    page.set_level(level(report.level));
    page.set_machine(ss(report.machine.map(degrees).unwrap_or_default()));
    page.set_machine_level(level(report.machine_level));
    page.set_headline(ss(&report.headline));
    page.set_summary(ss(&report.summary));
    page.set_advice(ss(report.advice.clone().unwrap_or_default()));
    page.set_missing(ss(report.missing.clone().unwrap_or_default()));
    let rows: Vec<TempRow> = report
        .sensors
        .iter()
        .map(|v| TempRow {
            kind: ss(v.sensor.kind.label()),
            device: ss(&v.sensor.label),
            figure: ss(degrees(v.sensor.celsius)),
            fill: v.fill,
            level: level(v.level),
            extra: ss(v
                .sensor
                .fan_rpm
                .map(|f| {
                    tr!(
                        format!("{} rpm", crate::fmt::int(f as u64)),
                        format!("{} tr/min", crate::fmt::int(f as u64))
                    )
                })
                .unwrap_or_default()),
            note: ss(v.note.clone().unwrap_or_default()),
        })
        .collect();
    page.set_rows(ModelRc::new(VecModel::from(rows)));
    crate::assistant::context(
        "thermal",
        || serde_json::json!({ "lines": thermal::lines(r) }),
    );
}

/// A new reading from vigil-app (or the preview's).
pub fn on_reading(ctx: &Ctx, ui: &AppWindow) {
    let reading = if mock::enabled() {
        Some(std::sync::Arc::new(mock::thermal_reading()))
    } else {
        vigil_app::thermal::latest(ctx)
    };
    if let Some(r) = reading {
        show(ui, &r);
    }
}
