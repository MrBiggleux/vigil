//! Activity, Timeline and Weekly report: pages that read the services' files
//! (journal, history, reports) rather than each measurement. They are built
//! when opened and when what they show changes, never at every report.
//!
//! Astuce Slint : a `slint::Timer` lives on the UI thread like the window, so
//! "mark as read in 1.2 s" or "reload every minute" needs no thread at all.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use vigil_app::activity::{self, ActivityState, NotifySettings};
use vigil_app::history::{self as app_history, HistoryState};
use vigil_app::weekly::{self as app_weekly, ReportEntry, WeeklySettings, WeeklyState};
use vigil_app::Ctx;
use vigil_core::background::Activity as BgActivity;
use vigil_core::health::Status;
use vigil_core::history::{Moment, Strain, Timeline};
use vigil_core::journal::{Event, EventKind, EventLevel, QuietTopic};
use vigil_core::tr;
use vigil_core::weekly::{WeekStats, WeeklyReport};

use crate::chart;
use crate::controller::{set_chart, ChartData};
use crate::fmt::{bytes, capitalize, clock, date, day_heading, hours, pct, rate, when};
use crate::mock;
use crate::{
    AppWindow, ChartBand, ChartSeries, EpisodeRow, EventRow, MomentApp, MomentEvent, QuietRow,
    VigilTheme, WeekApp, WeekDayBar, WeekFigure, WeekLine, WeekRec, XTick,
};

const MIN: u64 = 60_000;
const HOUR: u64 = 60 * MIN;
const DAY: u64 = 24 * HOUR;
const RANGES: [u64; 4] = [HOUR, 6 * HOUR, DAY, 7 * DAY];
/// The Timeline reloads this often while it is on screen: new samples arrive.
const TIMELINE_REFRESH: Duration = Duration::from_secs(60);
/// Journal events this close to the picked moment are shown with it.
const EVENT_WINDOW_MS: u64 = 10 * MIN;
/// The teaser shows a report this fresh.
const TEASER_MS: u64 = 3 * DAY;

thread_local! {
    static PAGES: RefCell<Option<Pages>> = const { RefCell::new(None) };
}

fn ss(s: impl Into<SharedString>) -> SharedString {
    s.into()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// Patches a model to `rows`: changed rows only, unless the length changed.
pub(crate) fn sync<T: Clone + PartialEq + 'static>(m: &VecModel<T>, rows: Vec<T>) {
    if m.row_count() != rows.len() {
        m.set_vec(rows);
        return;
    }
    for (i, row) in rows.into_iter().enumerate() {
        if m.row_data(i).as_ref() != Some(&row) {
            m.set_row_data(i, row);
        }
    }
}

fn list<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

// ---------- data sources: the services, or the simulated laptop ----------

pub fn events(ctx: &Ctx) -> Vec<Event> {
    if mock::enabled() {
        mock::events()
    } else {
        activity::events(ctx)
    }
}

pub fn unread(ctx: &Ctx) -> usize {
    if mock::enabled() {
        mock::unread()
    } else {
        ctx.state::<ActivityState>().unread()
    }
}

fn quiet_list(ctx: &Ctx) -> Vec<QuietTopic> {
    if mock::enabled() {
        mock::quiet_list()
    } else {
        activity::quiet_list(ctx.state::<ActivityState>())
    }
}

fn set_quiet(ctx: &Ctx, topic: &str, label: &str, on: bool) {
    if mock::enabled() {
        mock::set_quiet(topic, label, on);
    } else {
        activity::set_quiet(ctx, topic, label, on);
    }
}

fn weekly_entries(ctx: &Ctx) -> Vec<ReportEntry> {
    if mock::enabled() {
        mock::weekly_list()
    } else {
        app_weekly::weekly_list(ctx.state::<WeeklyState>())
    }
}

fn weekly_report(ctx: &Ctx, entry: Option<&ReportEntry>) -> Option<WeeklyReport> {
    if mock::enabled() {
        return Some(mock::weekly_report(entry.map(|e| e.id.as_str())));
    }
    app_weekly::weekly_get(
        entry.map(|e| e.id.clone()),
        entry.map(|e| e.manual),
        ctx.state::<WeeklyState>(),
    )
}

struct Pages {
    ctx: Ctx,
    ui: slint::Weak<AppWindow>,
    // Activity
    events: Rc<VecModel<EventRow>>,
    /// Events that were new when the page was opened: highlighted.
    fresh: HashSet<u64>,
    mark_read: slint::Timer,
    // Timeline
    timeline: Option<Timeline>,
    request: u64,
    picked: Option<u64>,
    refresh: slint::Timer,
    // Weekly report
    entries: Vec<ReportEntry>,
    report: Option<WeeklyReport>,
    /// Open this report next (from an Activity event).
    open_id: Option<String>,
    copied: slint::Timer,
    // Settings (the preview keeps them in memory only)
    notify: NotifySettings,
    weekly: WeeklySettings,
}

fn with<R>(f: impl FnOnce(&mut Pages) -> R) -> Option<R> {
    PAGES.with(|p| p.borrow_mut().as_mut().map(f))
}

pub fn install(ctx: Ctx, ui: &AppWindow) {
    crate::services::install(ctx.clone(), ui);
    crate::updates::install(ctx.clone(), ui);
    crate::storage::install(ctx.clone(), ui);
    crate::sysinfo::install(ctx.clone(), ui);
    crate::crashes::install(ctx.clone(), ui);
    let events = Rc::new(VecModel::default());
    ui.set_events(ModelRc::from(events.clone()));
    let notify = if mock::enabled() {
        NotifySettings::default()
    } else {
        activity::activity_settings(ctx.state::<ActivityState>())
    };
    let weekly = if mock::enabled() {
        WeeklySettings::default()
    } else {
        app_weekly::weekly_settings(ctx.state::<WeeklyState>())
    };
    PAGES.with(|p| {
        *p.borrow_mut() = Some(Pages {
            ctx,
            ui: ui.as_weak(),
            events,
            fresh: HashSet::new(),
            mark_read: slint::Timer::default(),
            timeline: None,
            request: 0,
            picked: None,
            refresh: slint::Timer::default(),
            entries: Vec::new(),
            report: None,
            open_id: None,
            copied: slint::Timer::default(),
            notify,
            weekly,
        })
    });
    with(|p| {
        p.settings_to_ui(ui);
        p.teaser(ui);
    });

    // Activity
    ui.on_activity_filter_changed({
        let ui = ui.as_weak();
        move |_| {
            if let Some(ui) = ui.upgrade() {
                with(|p| p.activity(&ui));
            }
        }
    });
    ui.on_activity_clear({
        let ui = ui.as_weak();
        move || {
            let Some(ui) = ui.upgrade() else { return };
            with(|p| {
                if mock::enabled() {
                    mock::clear();
                } else {
                    activity::activity_clear(p.ctx.state::<ActivityState>());
                }
                ui.set_unread(0);
                p.activity(&ui);
            });
        }
    });
    ui.on_notify_changed({
        let ui = ui.as_weak();
        move || {
            let Some(ui) = ui.upgrade() else { return };
            with(|p| {
                p.notify = NotifySettings {
                    system: ui.get_notify_system(),
                    min_level: match ui.get_notify_level() {
                        0 => EventLevel::Critical,
                        1 => EventLevel::Warning,
                        _ => EventLevel::Info,
                    },
                    resolved: ui.get_notify_resolved(),
                    only_in_background: ui.get_notify_background(),
                };
                if !mock::enabled() {
                    activity::activity_set_settings(
                        p.notify.clone(),
                        p.ctx.state::<ActivityState>(),
                    );
                }
            });
        }
    });
    ui.on_activity_quiet({
        let ui = ui.as_weak();
        move |topic, label, on| {
            let Some(ui) = ui.upgrade() else { return };
            with(|p| {
                set_quiet(&p.ctx, &topic, &label, on);
                p.activity(&ui);
            });
        }
    });
    ui.on_notify_test(|| {
        if let Some(ctx) = with(|p| p.ctx.clone()) {
            let _ = activity::activity_test(ctx);
        }
    });
    ui.on_open_report({
        let ui = ui.as_weak();
        move |id| {
            with(|p| p.open_id = Some(id.to_string()));
            if let Some(ui) = ui.upgrade() {
                ui.invoke_navigate("weekly".into());
            }
        }
    });

    // Timeline
    ui.on_tl_range_changed({
        let ui = ui.as_weak();
        move |_| {
            if let Some(ui) = ui.upgrade() {
                with(|p| {
                    p.timeline = None;
                    p.load_timeline(&ui);
                });
            }
        }
    });
    ui.on_tl_pick({
        let ui = ui.as_weak();
        move |i| {
            if let Some(ui) = ui.upgrade() {
                with(|p| p.pick(&ui, i));
            }
        }
    });

    // Weekly report
    ui.on_wk_week_changed({
        let ui = ui.as_weak();
        move |i| {
            let Some(ui) = ui.upgrade() else { return };
            with(|p| {
                let entry = p.entries.get(i.max(0) as usize).cloned();
                p.report = weekly_report(&p.ctx, entry.as_ref());
                p.weekly_page(&ui);
            });
        }
    });
    ui.on_wk_make({
        let ui = ui.as_weak();
        move || {
            let Some(u) = ui.upgrade() else { return };
            u.set_wk_making(true);
            let Some(ctx) = with(|p| p.ctx.clone()) else {
                return;
            };
            let ui = ui.clone();
            if mock::enabled() {
                slint::Timer::single_shot(Duration::from_millis(700), move || {
                    if let Some(ui) = ui.upgrade() {
                        ui.set_wk_making(false);
                        with(|p| p.load_weekly(&ui));
                    }
                });
                return;
            }
            vigil_app::rt::runtime().spawn(async move {
                let made = app_weekly::weekly_generate(ctx).await;
                let _ = ui.upgrade_in_event_loop(move |ui| {
                    ui.set_wk_making(false);
                    with(|p| {
                        if let Ok(r) = made {
                            p.open_id = Some(r.id.clone());
                            p.entries = weekly_entries(&p.ctx);
                            let manual = r.manual;
                            let index = p
                                .entries
                                .iter()
                                .position(|e| e.id == r.id && e.manual == manual);
                            p.report = Some(r);
                            p.week_list(&ui, index.unwrap_or(0));
                            p.weekly_page(&ui);
                            p.teaser(&ui);
                        }
                    });
                });
            });
        }
    });
    ui.on_wk_copied_text({
        let ui = ui.as_weak();
        move || {
            let Some(u) = ui.upgrade() else { return };
            u.set_wk_copied(true);
            let ui = ui.clone();
            with(|p| {
                p.copied.start(
                    slint::TimerMode::SingleShot,
                    Duration::from_millis(1800),
                    move || {
                        if let Some(ui) = ui.upgrade() {
                            ui.set_wk_copied(false);
                        }
                    },
                )
            });
        }
    });
    ui.on_wk_apps_tab_changed({
        let ui = ui.as_weak();
        move |_| {
            if let Some(ui) = ui.upgrade() {
                with(|p| p.week_apps(&ui));
            }
        }
    });

    // Settings › Weekly report
    ui.on_weekly_settings_changed({
        let ui = ui.as_weak();
        move || {
            let Some(ui) = ui.upgrade() else { return };
            with(|p| {
                p.weekly = WeeklySettings {
                    enabled: ui.get_weekly_enabled(),
                    day: ui.get_weekly_day().clamp(0, 6) as u8,
                };
                if !mock::enabled() {
                    app_weekly::weekly_set_settings(
                        p.weekly.clone(),
                        p.ctx.clone(),
                        p.ctx.state::<WeeklyState>(),
                    );
                }
            });
        }
    });
}

/// A page was opened.
pub fn open(ui: &AppWindow, view: &str) {
    with(|p| {
        if view != "timeline" {
            p.refresh.stop();
        }
        match view {
            "activity" => {
                p.fresh = events(&p.ctx)
                    .iter()
                    .filter(|e| !e.read)
                    .map(|e| e.id)
                    .collect();
                p.activity(ui);
                p.schedule_read();
            }
            "timeline" => p.load_timeline(ui),
            "weekly" => p.load_weekly(ui),
            _ => {}
        }
    });
    match view {
        "services" => crate::services::open(),
        "updates" => crate::updates::open(),
        "storage" => crate::storage::open(),
        "system" => crate::sysinfo::open(),
        "crashes" => crate::crashes::open(),
        _ => {}
    }
}

/// The journal changed (a new event, events marked read).
pub fn on_activity(ui: &AppWindow) {
    with(|p| {
        crate::assistant::context("activity", || serde_json::json!(events(&p.ctx)));
        if ui.get_view() == "activity" {
            p.activity(ui);
            p.schedule_read();
        }
    });
}

/// A weekly report was made.
pub fn on_weekly(ui: &AppWindow) {
    with(|p| {
        p.teaser(ui);
        if ui.get_view() == "weekly" {
            p.load_weekly(ui);
        }
    });
}

/// The language changed: everything worded in Rust is worded again.
pub fn relabel(ui: &AppWindow) {
    with(|p| {
        p.settings_to_ui(ui);
        p.teaser(ui);
        match ui.get_view().as_str() {
            "activity" => p.activity(ui),
            "timeline" => {
                if let Some(tl) = p.timeline.take() {
                    p.show_timeline(ui, tl);
                }
                if let Some(t) = p.picked {
                    p.load_moment(ui, t);
                }
            }
            "weekly" => p.load_weekly(ui),
            _ => {}
        }
    });
    crate::services::relabel(ui);
    crate::updates::relabel(ui);
    crate::storage::relabel(ui);
    crate::sysinfo::relabel(ui);
    crate::crashes::relabel(ui);
}

impl Pages {
    fn settings_to_ui(&self, ui: &AppWindow) {
        ui.set_notify_system(self.notify.system);
        ui.set_notify_level(match self.notify.min_level {
            EventLevel::Critical => 0,
            EventLevel::Warning => 1,
            _ => 2,
        });
        ui.set_notify_resolved(self.notify.resolved);
        ui.set_notify_background(self.notify.only_in_background);
        ui.set_weekly_enabled(self.weekly.enabled);
        ui.set_weekly_day(self.weekly.day as i32);
        ui.set_weekdays(list(
            (0..7).map(|d| ss(crate::fmt::weekday(d, true))).collect(),
        ));
    }

    // ---------- Activity ----------

    /// Marks everything read a moment after the page is seen (the badge goes).
    fn schedule_read(&self) {
        let ui = self.ui.clone();
        let ctx = self.ctx.clone();
        self.mark_read.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(1200),
            move || {
                if mock::enabled() {
                    mock::mark_read();
                } else {
                    activity::activity_mark_read(ctx.state::<ActivityState>());
                }
                if let Some(ui) = ui.upgrade() {
                    ui.set_unread(0);
                    ui.set_away_count(0);
                }
            },
        );
    }

    fn activity(&self, ui: &AppWindow) {
        let all = events(&self.ctx);
        let quiet = quiet_list(&self.ctx);
        ui.set_quiet_rows(list(
            quiet
                .iter()
                .map(|q| QuietRow {
                    topic: ss(&q.topic),
                    label: ss(&q.label),
                    since: ss(tr!(
                        format!("Quiet since {}", date(q.since_ms)),
                        format!("Silencieuse depuis le {}", date(q.since_ms))
                    )),
                })
                .collect(),
        ));
        ui.set_has_events(!all.is_empty());
        let filter = ui.get_activity_filter();
        let mut rows: Vec<EventRow> = Vec::new();
        let mut day = String::new();
        for e in all.iter().rev().filter(|e| keep(e, filter)) {
            let heading = day_heading(e.at_ms);
            if heading != day {
                if let Some(last) = rows.last_mut() {
                    last.last = true;
                }
                rows.push(EventRow {
                    heading: true,
                    title: ss(heading.to_uppercase()),
                    ..Default::default()
                });
                day = heading;
            }
            // A change made without Vigil: a badge says so, not a paragraph.
            let (text, external) = if e.kind == EventKind::Updates {
                vigil_app::software::split_external(&e.body)
            } else {
                (e.body.as_str(), false)
            };
            let (body, tip) = match text.split_once("\n\n") {
                Some((a, b)) => (a, b),
                None => (text, ""),
            };
            let first = rows.last().is_some_and(|r| r.heading);
            rows.push(EventRow {
                heading: false,
                title: ss(&e.title),
                body: ss(body),
                tip: ss(tip),
                time: ss(clock(e.at_ms)),
                icon: icon(e),
                level: match e.level {
                    EventLevel::Info => 0,
                    EventLevel::Success => 1,
                    EventLevel::Warning => 2,
                    EventLevel::Critical => 3,
                },
                fresh: self.fresh.contains(&e.id),
                report: ss(if e.kind == EventKind::Report {
                    e.subject
                        .as_deref()
                        .and_then(|s| s.strip_prefix("weekly:"))
                        .unwrap_or("latest")
                } else {
                    ""
                }),
                first,
                last: false,
                // Problems that come back can be made quiet.
                topic: ss(match (&e.topic, e.kind) {
                    (Some(t), EventKind::Problem) => t.as_str(),
                    _ => "",
                }),
                quiet: e.quiet,
                quieted: e
                    .topic
                    .as_deref()
                    .is_some_and(|t| quiet.iter().any(|q| q.topic == t)),
                page: ss(match e.subject.as_deref() {
                    Some("crashes") => "crashes",
                    Some("crashes:apps") => "crashes-apps",
                    _ => "",
                }),
                external,
            });
        }
        if let Some(last) = rows.last_mut() {
            last.last = true;
        }
        sync(&self.events, rows);
    }

    // ---------- Timeline ----------

    fn load_timeline(&mut self, ui: &AppWindow) {
        self.request += 1;
        let request = self.request;
        if self.timeline.is_none() {
            ui.set_tl_loading(true);
        }
        let span = RANGES[ui.get_tl_range().clamp(0, 3) as usize];
        let to = now_ms();
        let from = to.saturating_sub(span);
        // Every minute while the page is on screen and someone looks.
        let weak = self.ui.clone();
        self.refresh
            .start(slint::TimerMode::Repeated, TIMELINE_REFRESH, move || {
                if let Some(ui) = weak.upgrade() {
                    if ui.get_view() == "timeline"
                        && ui.window().is_visible()
                        && !ui.window().is_minimized()
                    {
                        with(|p| p.load_timeline(&ui));
                    }
                }
            });
        if mock::enabled() {
            let tl = mock::timeline(from, to);
            self.show_timeline(ui, tl);
            return;
        }
        let ctx = self.ctx.clone();
        let weak = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let result = app_history::history_timeline(from, to, ctx.state::<HistoryState>()).await;
            let _ = weak.upgrade_in_event_loop(move |ui| {
                with(|p| {
                    // An answer to an older request (another period) is ignored.
                    if p.request != request {
                        return;
                    }
                    match result {
                        Ok(tl) => {
                            ui.set_tl_error(ss(""));
                            p.show_timeline(&ui, tl);
                        }
                        Err(e) => {
                            ui.set_tl_loading(false);
                            ui.set_tl_error(ss(e));
                        }
                    }
                });
            });
        });
    }

    fn show_timeline(&mut self, ui: &AppWindow, tl: Timeline) {
        ui.set_tl_loading(false);
        let theme = ui.global::<VigilTheme>();
        let n = tl.points.len();
        let times: Vec<u64> = tl.points.iter().map(|p| p.t).collect();
        let empty = tl.points.iter().all(|p| p.cpu.is_none());
        ui.set_tl_empty(empty);
        let range = ui.get_tl_range().clamp(0, 3) as usize;
        let span = tl.to.saturating_sub(tl.from);

        // Summary: slowdowns, and how much of the period was measured.
        let count = tl.episodes.len();
        ui.set_tl_has_slowdowns(count > 0);
        ui.set_tl_slowdown_text(ss(match count {
            0 => tr!("No slowdown", "Aucun ralentissement").to_owned(),
            1 => tr!("1 slowdown", "1 ralentissement").to_owned(),
            n => tr!(format!("{n} slowdowns"), format!("{n} ralentissements")),
        }));
        let missing: u64 = tl
            .gaps
            .iter()
            .map(|g| g.to.min(tl.to).saturating_sub(g.from.max(tl.from)))
            .sum();
        let range_label = match range {
            0 => "1\u{a0}h".to_owned(),
            1 => "6\u{a0}h".to_owned(),
            2 => "24\u{a0}h".to_owned(),
            _ => tr!("7 days", "7 jours").to_owned(),
        };
        let measured = hours(span.saturating_sub(missing));
        ui.set_tl_coverage(ss(tr!(
            format!("Measured {measured} out of {range_label}"),
            format!("Mesuré {measured} sur {range_label}")
        )));

        // Processor and memory, with the dashed parts.
        let cpu: Vec<Option<f64>> = tl.points.iter().map(|p| p.cpu.map(f64::from)).collect();
        let memory: Vec<Option<f64>> = tl.points.iter().map(|p| p.memory.map(f64::from)).collect();
        let commit: Vec<Option<f64>> = tl.points.iter().map(|p| p.commit.map(f64::from)).collect();
        let bg: Vec<Option<f64>> = tl
            .points
            .iter()
            .map(|p| p.background.map(f64::from))
            .collect();
        let has_commit = commit.iter().any(Option::is_some);
        let has_bg = bg.iter().flatten().any(|v| *v >= 1.0);
        ui.set_tl_has_bg(has_bg);
        let mut load: Vec<(String, Vec<Option<f64>>, slint::Color, bool)> = vec![
            (
                tr!("Processor", "Processeur").into(),
                cpu,
                theme.get_m_cpu(),
                false,
            ),
            (
                tr!("Memory", "Mémoire").into(),
                memory,
                theme.get_m_memory(),
                false,
            ),
        ];
        if has_commit {
            load.push((
                tr!("Virtual memory", "Mémoire virtuelle").into(),
                commit,
                theme.get_m_memory(),
                true,
            ));
        }
        if has_bg {
            load.push((
                tr!("Forced background work", "Arrière-plan imposé").into(),
                bg,
                theme.get_m_cpu(),
                true,
            ));
        }
        ui.set_tl_load(list(series(&load, 100.0)));
        ui.set_tl_load_ticks(list(
            chart::ticks(100.0, |v| pct(v, 0))
                .into_iter()
                .map(ss)
                .collect(),
        ));
        set_chart(
            3,
            ChartData {
                times: times.clone(),
                series: load
                    .iter()
                    .map(|(l, v, _, _)| (l.clone(), v.clone()))
                    .collect(),
                top: 100.0,
                clock: true,
                ..Default::default()
            },
        );

        // Disk and network.
        let disk: Vec<Option<f64>> = tl.points.iter().map(|p| p.disk.map(|v| v as f64)).collect();
        let net: Vec<Option<f64>> = tl
            .points
            .iter()
            .map(|p| match (p.received, p.sent) {
                (Some(r), Some(s)) => Some((r + s) as f64),
                _ => None,
            })
            .collect();
        let max = disk
            .iter()
            .chain(net.iter())
            .flatten()
            .fold(0.0f64, |a, b| a.max(*b));
        let top = chart::nice_bytes_ceil(max * 1.15).max(1024.0);
        let io = vec![
            (
                tr!("Disk", "Disque").to_owned(),
                disk,
                theme.get_m_disk(),
                false,
            ),
            (
                tr!("Network", "Réseau").to_owned(),
                net,
                theme.get_m_net(),
                false,
            ),
        ];
        ui.set_tl_io(list(series(&io, top)));
        ui.set_tl_io_ticks(list(
            chart::ticks(top, |v| rate(v as u64))
                .into_iter()
                .map(ss)
                .collect(),
        ));
        set_chart(
            4,
            ChartData {
                times: times.clone(),
                series: io
                    .iter()
                    .map(|(l, v, _, _)| (l.clone(), v.clone()))
                    .collect(),
                top,
                per_second: true,
                clock: true,
                ..Default::default()
            },
        );

        // Shaded periods and the time axis.
        let (t0, t1) = (
            times.first().copied().unwrap_or(tl.from),
            times.last().copied().unwrap_or(tl.to),
        );
        let x = |t: u64| ((t.clamp(t0, t1) - t0) as f64 / (t1 - t0).max(1) as f64) as f32;
        let mut bands: Vec<ChartBand> = tl
            .gaps
            .iter()
            .map(|g| ChartBand {
                start: x(g.from),
                end: x(g.to),
                kind: 1,
            })
            .collect();
        bands.extend(tl.episodes.iter().map(|e| ChartBand {
            start: x(e.from),
            end: x(e.to),
            kind: 0,
        }));
        ui.set_tl_bands(list(bands));
        ui.set_tl_x_ticks(list(axis(t0, t1, range)));
        ui.set_tl_points(n as i32);

        // Slowdowns, newest first.
        let nearest = |t: u64| nearest(&times, t) as i32;
        let episodes: Vec<EpisodeRow> = tl
            .episodes
            .iter()
            .rev()
            .map(|e| EpisodeRow {
                when: ss(format!(
                    "{} · {}",
                    capitalize(&when(e.from)),
                    hours(e.to - e.from)
                )),
                title: ss(&e.title),
                detail: ss(&e.detail),
                strains: list(e.strains.iter().map(|s| ss(strain_name(*s))).collect()),
                background: e.background.is_some(),
                index: nearest((e.from + e.to) / 2),
            })
            .collect();
        ui.set_tl_episodes(list(episodes));
        ui.set_tl_selected(self.picked.map(nearest).unwrap_or(-1));
        crate::assistant::context("timeline", || serde_json::json!(tl));
        self.timeline = Some(tl);
    }

    fn pick(&mut self, ui: &AppWindow, index: i32) {
        let Some(t) = self
            .timeline
            .as_ref()
            .and_then(|tl| tl.points.get(index.max(0) as usize))
            .map(|p| p.t)
        else {
            return;
        };
        self.picked = Some(t);
        ui.set_tl_selected(index);
        self.load_moment(ui, t);
    }

    fn load_moment(&self, ui: &AppWindow, t: u64) {
        ui.set_tl_picked(true);
        ui.set_tl_m_title(ss(capitalize(&when(t))));
        ui.set_tl_m_state(0);
        // The journal around then is known right away.
        let mut nearby: Vec<Event> = events(&self.ctx)
            .into_iter()
            .filter(|e| e.at_ms.abs_diff(t) <= EVENT_WINDOW_MS)
            .collect();
        nearby.sort_by_key(|e| e.at_ms);
        nearby.truncate(6);
        ui.set_tl_m_events(list(
            nearby
                .iter()
                .map(|e| MomentEvent {
                    time: ss(clock(e.at_ms)),
                    title: ss(&e.title),
                    level: match e.level {
                        EventLevel::Info => 0,
                        EventLevel::Success => 1,
                        EventLevel::Warning => 2,
                        EventLevel::Critical => 3,
                    },
                })
                .collect(),
        ));
        if mock::enabled() {
            show_moment(ui, mock::moment(t));
            return;
        }
        let ctx = self.ctx.clone();
        let weak = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let m = app_history::history_moment(t, ctx.state::<HistoryState>())
                .await
                .ok()
                .flatten();
            let _ = weak.upgrade_in_event_loop(move |ui| {
                // Another moment was picked meanwhile: drop this one.
                if with(|p| p.picked) == Some(Some(t)) {
                    show_moment(&ui, m);
                }
            });
        });
    }

    // ---------- Weekly report ----------

    fn load_weekly(&mut self, ui: &AppWindow) {
        self.entries = weekly_entries(&self.ctx);
        let wanted = self.open_id.take();
        let index = wanted
            .as_deref()
            .and_then(|id| self.entries.iter().position(|e| e.id == id))
            .unwrap_or(0);
        self.report = weekly_report(&self.ctx, self.entries.get(index));
        crate::assistant::context("weekly", || serde_json::json!(self.report));
        self.week_list(ui, index);
        self.weekly_page(ui);
    }

    fn week_list(&self, ui: &AppWindow, index: usize) {
        let manual = tr!("made on request", "fait à la demande");
        ui.set_wk_weeks(list(
            self.entries
                .iter()
                .map(|e| {
                    let p = crate::fmt::period(e.from, e.to);
                    ss(if e.manual {
                        format!("{p} · {manual}")
                    } else {
                        p
                    })
                })
                .collect(),
        ));
        ui.set_wk_week(index as i32);
    }

    fn weekly_page(&self, ui: &AppWindow) {
        ui.set_wk_loading(false);
        let Some(r) = &self.report else {
            ui.set_wk_has_report(false);
            let day = crate::fmt::weekday(self.weekly.day as usize, true);
            ui.set_wk_empty_text(ss(if self.weekly.enabled {
                tr!(
                    format!("Vigil makes one every {day} from 8 a.m., from what it measured during the week. Keep it running in the tray for the full picture, or make one now."),
                    format!("Vigil en fait un chaque {day} à partir de 8\u{a0}h, d'après ce qu'il a mesuré pendant la semaine. Laissez-le tourner dans la zone de notification pour une image complète, ou faites-en un maintenant.")
                )
            } else {
                tr!(
                    "Weekly reports are turned off. You can turn them on in Settings › General.",
                    "Les bilans de la semaine sont désactivés. Vous pouvez les activer dans Réglages › Général."
                )
                .to_owned()
            }));
            return;
        };
        ui.set_wk_has_report(true);
        let manual = tr!("made on request", "fait à la demande");
        let mut period = crate::fmt::period(r.from, r.to);
        if r.manual {
            period = format!("{period} · {manual}");
        }
        ui.set_wk_period(ss(period.to_uppercase()));
        ui.set_wk_verdict(status(r.verdict));
        ui.set_wk_verdict_text(ss(match r.verdict {
            Status::Good => tr!("Good week", "Bonne semaine"),
            Status::Watch => tr!("To look at", "À regarder"),
            Status::Problem => tr!("Difficult week", "Semaine difficile"),
        }));
        ui.set_wk_headline(ss(&r.headline));
        ui.set_wk_subline(ss(&r.subline));
        ui.set_wk_comparison(ss(r.comparison.clone().unwrap_or_default()));
        ui.set_wk_thin(r.thin);
        ui.set_wk_figures(list(figures(&r.stats, r.previous.as_ref())));
        ui.set_wk_days(list(days(r)));

        // The worst slowdown.
        match &r.worst {
            Some(w) => {
                ui.set_wk_has_worst(true);
                ui.set_wk_worst_title(ss(match w.strain {
                    Strain::Cpu => tr!("Processor saturated", "Processeur saturé"),
                    Strain::Memory => tr!("Memory almost full", "Mémoire presque pleine"),
                    Strain::Commit => tr!(
                        "Virtual memory almost full",
                        "Mémoire virtuelle presque pleine"
                    ),
                }));
                let (d, peak) = (hours(w.to - w.from), pct(w.peak as f64, 0));
                ui.set_wk_worst_when(ss(format!(
                    "{} · {}",
                    crate::fmt::long_moment(w.from),
                    tr!(format!("{d}, up to {peak}"), format!("{d}, jusqu'à {peak}"))
                )));
                let names = w.culprits.join(", ");
                ui.set_wk_worst_with(ss(if w.culprits.is_empty() {
                    String::new()
                } else {
                    tr!(format!("With {names}."), format!("Avec {names}."))
                }));
            }
            None => ui.set_wk_has_worst(false),
        }
        ui.set_wk_culprits(list(
            r.culprits
                .iter()
                .map(|c| WeekLine {
                    name: ss(&c.name),
                    value: ss(format!(
                        "{} · {}",
                        slowdowns(c.slowdowns),
                        hours(c.slowdown_ms)
                    )),
                    ..Default::default()
                })
                .collect(),
        ));

        // Forced background work.
        ui.set_wk_bg_text(ss(r.background_text.clone().unwrap_or_default()));
        ui.set_wk_background(list(
            r.background
                .iter()
                .map(|b| {
                    let activity = BgActivity::from_key(&b.activity);
                    let name = if b.name.is_empty() {
                        activity
                            .map(|a| a.name().to_owned())
                            .unwrap_or_else(|| b.activity.clone())
                    } else {
                        b.name.clone()
                    };
                    let d = hours(b.ms);
                    WeekLine {
                        name: ss(name),
                        value: ss(match b.episodes {
                            1 => tr!(format!("1 time · {d}"), format!("1 fois · {d}")),
                            n => tr!(format!("{n} times · {d}"), format!("{n} fois · {d}")),
                        }),
                        detail: ss(activity.map(|a| a.explain()).unwrap_or_default()),
                        ..Default::default()
                    }
                })
                .collect(),
        ));

        // What to do.
        ui.set_wk_recs(list(
            r.recommendations
                .iter()
                .map(|x| WeekRec {
                    title: ss(&x.title),
                    detail: ss(&x.detail),
                    target: ss(&x.target),
                    action: ss(format!("{} →", go_to(&x.target))),
                })
                .collect(),
        ));
        self.week_apps(ui);

        // Health, leaks, updates, drive.
        ui.set_wk_health(list(
            r.health
                .iter()
                .map(|h| WeekLine {
                    name: ss(&h.title),
                    value: ss(if h.anticipate {
                        tr!("To plan", "À prévoir")
                    } else {
                        match h.status {
                            Status::Good => tr!("Fine", "En ordre"),
                            Status::Watch => tr!("To watch", "À surveiller"),
                            Status::Problem => tr!("Problem", "Problème"),
                        }
                    }),
                    detail: ss(&h.summary),
                    status: status(h.status),
                    badge: false,
                })
                .collect(),
        ));
        ui.set_wk_leaks(list(
            r.leaks
                .iter()
                .map(|l| {
                    let day = crate::fmt::weekday(crate::fmt::weekday_of(l.at_ms), true);
                    WeekLine {
                        name: ss(&l.name),
                        detail: ss(tr!(
                            format!("Memory kept growing without coming back down ({day})."),
                            format!("Sa mémoire a grimpé sans redescendre ({day}).")
                        )),
                        ..Default::default()
                    }
                })
                .collect(),
        ));
        ui.set_wk_updates(list(
            r.updates
                .iter()
                .take(6)
                .map(|u| WeekLine {
                    name: ss(&u.name),
                    value: ss(u.to.clone().unwrap_or_default()),
                    badge: u.important,
                    ..Default::default()
                })
                .collect(),
        ));
        let more = r.updates.len().saturating_sub(6);
        ui.set_wk_updates_more(ss(match more {
            0 => String::new(),
            1 => tr!("+ 1 more", "+ 1 autre").to_owned(),
            n => tr!(format!("+ {n} more"), format!("+ {n} autres")),
        }));
        match &r.drive {
            Some(d) => {
                let mount = d.mount.trim_end_matches(['\\', '/']);
                let mount = if mount.is_empty() {
                    d.mount.as_str()
                } else {
                    mount
                };
                ui.set_wk_has_drive(true);
                ui.set_wk_drive_title(ss(tr!(
                    format!("Space on {mount}"),
                    format!("Espace sur {mount}")
                )));
                let free_pct = if d.total > 0 {
                    d.free as f64 * 100.0 / d.total as f64
                } else {
                    0.0
                };
                ui.set_wk_drive_fill((1.0 - free_pct / 100.0) as f32);
                let (free, share) = (bytes(d.free), pct(free_pct, 0));
                ui.set_wk_drive_free(ss(tr!(
                    format!("{free} free ({share})"),
                    format!("{free} libres ({share})")
                )));
                ui.set_wk_drive_change(ss(match d.change {
                    Some(c) if c.unsigned_abs() >= 256 * 1024 * 1024 => {
                        let v = bytes(c.unsigned_abs());
                        if c < 0 {
                            tr!(
                                format!("{v} less than a week ago"),
                                format!("{v} de moins qu'il y a une semaine")
                            )
                        } else {
                            tr!(
                                format!("{v} more than a week ago"),
                                format!("{v} de plus qu'il y a une semaine")
                            )
                        }
                    }
                    _ => String::new(),
                }));
            }
            None => {
                ui.set_wk_has_drive(false);
                ui.set_wk_drive_title(ss(tr!("Space on —", "Espace sur —")));
            }
        }
        ui.set_wk_report_text(ss(markdown(r)));
    }

    fn week_apps(&self, ui: &AppWindow) {
        let Some(r) = &self.report else { return };
        let tab = ui.get_wk_apps_tab();
        let rows = match tab {
            0 => &r.top_cpu,
            1 => &r.top_memory,
            _ => &r.top_network,
        };
        let value = |a: &vigil_core::weekly::AppWeek| match tab {
            0 => a.cpu as f64,
            1 => a.memory as f64,
            _ => a.network as f64,
        };
        let max = rows.iter().map(value).fold(1e-9, f64::max);
        ui.set_wk_apps(list(
            rows.iter()
                .map(|a| WeekApp {
                    name: ss(&a.name),
                    text: ss(match tab {
                        0 => {
                            let v = pct(a.cpu as f64, 1);
                            tr!(
                                format!("{v} of the processor on average"),
                                format!("{v} du processeur en moyenne")
                            )
                        }
                        1 => {
                            let v = bytes(a.memory);
                            tr!(format!("{v} on average"), format!("{v} en moyenne"))
                        }
                        _ => {
                            let v = bytes(a.network);
                            tr!(format!("{v} transferred"), format!("{v} échangés"))
                        }
                    }),
                    fill: (value(a) / max) as f32,
                })
                .collect(),
        ));
    }

    /// The Overview banner: a report less than 3 days old.
    fn teaser(&self, ui: &AppWindow) {
        let latest = weekly_report(&self.ctx, weekly_entries(&self.ctx).first());
        match latest {
            Some(r) if now_ms().saturating_sub(r.generated_at_ms) <= TEASER_MS => {
                ui.set_teaser(true);
                ui.set_teaser_headline(ss(&r.headline));
                ui.set_teaser_tone(status(r.verdict));
            }
            _ => ui.set_teaser(false),
        }
    }
}

// ---------- helpers ----------

/// The Activity filters: everything, problems, back to normal, installed
/// apps, background, services, your actions & AI, remote access.
fn keep(e: &Event, filter: i32) -> bool {
    let subject = e.subject.as_deref().unwrap_or("");
    match filter {
        1 => e.kind == EventKind::Problem,
        2 => matches!(
            e.kind,
            EventKind::Resolved | EventKind::Status | EventKind::Report
        ),
        3 => {
            e.kind == EventKind::Updates
                || subject == "updates"
                // Software actions recorded before they carried the "updates" subject.
                || (e.kind == EventKind::Action
                    && ["Updated ", "Couldn't update ", "Finished updating ", "Finished installing ", "Opened the installer", "Opened a downloaded installer"]
                        .iter()
                        .any(|p| e.title.starts_with(p)))
        }
        4 => {
            subject.starts_with("bg-episode:")
                || subject.starts_with(vigil_app::scripts::SUBJECT_PREFIX)
        }
        5 => subject.starts_with("service:"),
        6 => matches!(e.kind, EventKind::Action | EventKind::Ai),
        7 => subject.starts_with("remote:"),
        _ => true,
    }
}

/// The event's icon (`EventRow.icon` in types.slint). Pictures, not characters:
/// Windows' fonts lack several of the symbols once used here.
fn icon(e: &Event) -> i32 {
    let script = e
        .subject
        .as_deref()
        .is_some_and(|s| s.starts_with(vigil_app::scripts::SUBJECT_PREFIX));
    match e.kind {
        EventKind::Resolved | EventKind::Status => 2,
        EventKind::Action => 3,
        EventKind::Ai => 4,
        EventKind::Updates => 5,
        EventKind::Report => 6,
        EventKind::Problem if script => 7,
        EventKind::Problem if e.level == EventLevel::Critical => 1,
        EventKind::Problem => 0,
    }
}

fn series(rows: &[(String, Vec<Option<f64>>, slint::Color, bool)], top: f64) -> Vec<ChartSeries> {
    rows.iter()
        .map(|(label, values, color, dashed)| ChartSeries {
            path: ss(if *dashed {
                chart::dashed_path(values, top, 7.0, 5.0)
            } else {
                chart::path(values, top)
            }),
            color: *color,
            label: ss(label),
            last_y: values
                .last()
                .copied()
                .flatten()
                .map(|v| chart::y(v, top))
                .unwrap_or(-1.0),
            faint: false,
            dashed: *dashed,
        })
        .collect()
}

fn nearest(times: &[u64], t: u64) -> usize {
    match times.binary_search(&t) {
        Ok(i) => i,
        Err(0) => 0,
        Err(i) if i >= times.len() => times.len().saturating_sub(1),
        Err(i) => {
            if t - times[i - 1] <= times[i] - t {
                i - 1
            } else {
                i
            }
        }
    }
}

/// Labels under the Timeline's charts: round local times, or days for a week.
fn axis(t0: u64, t1: u64, range: usize) -> Vec<XTick> {
    use chrono::{Local, TimeZone, Timelike};
    if t1 <= t0 {
        return Vec::new();
    }
    let (step, keep): (u64, Box<dyn Fn(u32, u32) -> bool>) = match range {
        0 => (15 * MIN, Box::new(|_, _| true)),
        1 => (HOUR, Box::new(|_, _| true)),
        2 => (HOUR, Box::new(|h, _| h % 4 == 0)),
        _ => (HOUR, Box::new(|h, _| h == 0)),
    };
    let mut out = Vec::new();
    let mut t = t0.div_ceil(step) * step;
    while t <= t1 {
        if let Some(d) = Local.timestamp_millis_opt(t as i64).single() {
            if d.minute() % 15 == 0 && keep(d.hour(), d.minute()) {
                let label = if range == 3 {
                    use chrono::Datelike;
                    format!(
                        "{} {}",
                        crate::fmt::weekday(d.weekday().num_days_from_monday() as usize, false),
                        d.day()
                    )
                } else {
                    clock(t)
                };
                out.push(XTick {
                    pos: ((t - t0) as f64 / (t1 - t0) as f64) as f32,
                    label: ss(label),
                });
            }
        }
        t += step;
    }
    out
}

fn strain_name(s: Strain) -> &'static str {
    match s {
        Strain::Cpu => tr!("Processor", "Processeur"),
        Strain::Memory => tr!("Memory", "Mémoire"),
        Strain::Commit => tr!("Virtual memory", "Mémoire virtuelle"),
    }
}

fn show_moment(ui: &AppWindow, m: Option<Moment>) {
    let Some(m) = m else {
        ui.set_tl_m_state(1);
        return;
    };
    let p = &m.point;
    ui.set_tl_m_figures(list(vec![
        ss(pct(p.cpu.unwrap_or_default() as f64, 0)),
        ss(pct(p.memory.unwrap_or_default() as f64, 0)),
        ss(rate(p.disk.unwrap_or_default())),
        ss(rate(
            p.received.unwrap_or_default() + p.sent.unwrap_or_default(),
        )),
    ]));
    ui.set_tl_m_bg(ss(match &m.background {
        Some(b) => {
            let name = BgActivity::from_key(&b.activity)
                .map(|a| a.name().to_owned())
                .unwrap_or_else(|| b.name.clone());
            let cpu = pct(b.cpu as f64, 0);
            tr!(
                format!("Background: {name}, {cpu} of the processor"),
                format!("Arrière-plan\u{a0}: {name}, {cpu} du processeur")
            )
        }
        None => String::new(),
    }));
    ui.set_tl_m_why_title(ss(m
        .episode
        .as_ref()
        .map(|e| e.title.clone())
        .unwrap_or_default()));
    ui.set_tl_m_why_detail(ss(m
        .episode
        .as_ref()
        .map(|e| e.detail.clone())
        .unwrap_or_default()));
    ui.set_tl_m_apps(list(
        m.apps
            .iter()
            .take(8)
            .map(|a| MomentApp {
                name: ss(&a.name),
                cpu: ss(pct(a.cpu as f64, if a.cpu < 10.0 { 1 } else { 0 })),
                mem: ss(bytes(a.memory)),
            })
            .collect(),
    ));
    ui.set_tl_m_state(2);
}

fn status(s: Status) -> i32 {
    match s {
        Status::Good => 0,
        Status::Watch => 1,
        Status::Problem => 2,
    }
}

fn slowdowns(n: u32) -> String {
    if n <= 1 {
        tr!(format!("{n} slowdown"), format!("{n} ralentissement"))
    } else {
        tr!(format!("{n} slowdowns"), format!("{n} ralentissements"))
    }
}

fn go_to(target: &str) -> &'static str {
    match target {
        "timeline" => tr!("Open the Timeline", "Ouvrir la Chronologie"),
        "apps" => tr!("Open Apps", "Ouvrir Applications"),
        "memory" => tr!("Open Memory", "Ouvrir Mémoire"),
        "updates" => tr!("Open Updates", "Ouvrir Mises à jour"),
        "storage" => tr!("Open Storage", "Ouvrir Stockage"),
        "system" => tr!("Open System info", "Ouvrir Infos système"),
        _ => tr!("Open Settings", "Ouvrir les réglages"),
    }
}

/// The figures row, each with how it moved since last week (lower is better
/// for most).
fn figures(s: &WeekStats, p: Option<&WeekStats>) -> Vec<WeekFigure> {
    enum Unit {
        Hours,
        Count,
        Pct,
    }
    let item = |label: &str, value: String, now: Option<f64>, before: Option<f64>, unit: Unit| {
        let (delta, trend) = match (now, before) {
            (Some(n), Some(b)) => {
                let d = n - b;
                let flat = d.abs()
                    < if matches!(unit, Unit::Hours) {
                        60_000.0
                    } else {
                        0.5
                    };
                let text = if flat {
                    tr!("same as last week", "comme la semaine dernière").to_owned()
                } else {
                    let v = match unit {
                        Unit::Hours => hours(d.abs() as u64),
                        Unit::Count => format!("{}", d.abs() as u64),
                        Unit::Pct => pct(d.abs(), 0),
                    };
                    format!("{} {v}", if d < 0.0 { "↓" } else { "↑" })
                };
                // Lower is better for every compared figure.
                (
                    text,
                    if flat {
                        0
                    } else if d < 0.0 {
                        1
                    } else {
                        2
                    },
                )
            }
            _ => (String::new(), -1),
        };
        WeekFigure {
            label: ss(label.to_uppercase()),
            value: ss(value),
            delta: ss(delta),
            trend,
        }
    };
    vec![
        item(
            tr!("Measured", "Mesuré"),
            hours(s.measured_ms),
            None,
            None,
            Unit::Hours,
        ),
        item(
            tr!("Slowdowns", "Ralentissements"),
            s.slowdowns.to_string(),
            Some(s.slowdowns as f64),
            p.map(|p| p.slowdowns as f64),
            Unit::Count,
        ),
        item(
            tr!("Time slowed down", "Temps ralenti"),
            hours(s.slowdown_ms),
            Some(s.slowdown_ms as f64),
            p.map(|p| p.slowdown_ms as f64),
            Unit::Hours,
        ),
        item(
            tr!("Average processor", "Processeur en moyenne"),
            s.avg_cpu
                .map(|v| pct(v as f64, 0))
                .unwrap_or_else(|| "—".into()),
            s.avg_cpu.map(f64::from),
            p.and_then(|p| p.avg_cpu).map(f64::from),
            Unit::Pct,
        ),
        item(
            tr!("Average memory", "Mémoire en moyenne"),
            s.avg_memory
                .map(|v| pct(v as f64, 0))
                .unwrap_or_else(|| "—".into()),
            s.avg_memory.map(f64::from),
            p.and_then(|p| p.avg_memory).map(f64::from),
            Unit::Pct,
        ),
        item(
            tr!("Network data", "Données réseau"),
            bytes(s.network),
            None,
            None,
            Unit::Count,
        ),
    ]
}

/// Seven columns: the measured part of each day, and its slowed-down part.
fn days(r: &WeeklyReport) -> Vec<WeekDayBar> {
    let max = r
        .days
        .iter()
        .map(|d| d.measured_ms)
        .max()
        .unwrap_or(0)
        .max(HOUR) as f64;
    r.days
        .iter()
        .map(|d| {
            let name = crate::fmt::weekday(crate::fmt::weekday_of(d.start), false);
            WeekDayBar {
                day: ss(capitalize(name)),
                value: ss(if d.measured_ms > 0 {
                    hours(d.measured_ms)
                } else {
                    String::new()
                }),
                tip: ss(""),
                measured: (d.measured_ms as f64 / max) as f32,
                slow: (d.slowdown_ms as f64 / max).max(if d.slowdown_ms > 0 { 0.03 } else { 0.0 })
                    as f32,
                note: ss(if d.measured_ms == 0 {
                    "—".to_owned()
                } else if d.slowdowns > 0 {
                    format!("{}×", d.slowdowns)
                } else {
                    tr!("ok", "ok").to_owned()
                }),
                warn: d.slowdowns > 0,
            }
        })
        .collect()
}

/// The report as Markdown, to paste in a message to IT: figures and app names only.
fn markdown(r: &WeeklyReport) -> String {
    let s = &r.stats;
    let colon = tr!(":", "\u{202f}:");
    let mut lines = vec![
        format!(
            "# {} — {}",
            tr!("Vigil weekly report", "Bilan de la semaine Vigil"),
            crate::fmt::period(r.from, r.to)
        ),
        String::new(),
        format!("**{}**", r.headline),
        String::new(),
        [Some(r.subline.clone()), r.comparison.clone()]
            .into_iter()
            .flatten()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        String::new(),
        format!("## {}", tr!("Figures", "Chiffres")),
        String::new(),
    ];
    let mut row = |label: &str, value: String| lines.push(format!("- {label}{colon} {value}"));
    row(tr!("Measured", "Mesuré"), hours(s.measured_ms));
    row(
        tr!("Slowdowns", "Ralentissements"),
        format!("{} ({})", s.slowdowns, hours(s.slowdown_ms)),
    );
    if let Some(v) = s.avg_cpu {
        row(
            tr!("Average processor", "Processeur en moyenne"),
            pct(v as f64, 0),
        );
    }
    if let Some(v) = s.avg_memory {
        row(
            tr!("Average memory", "Mémoire en moyenne"),
            pct(v as f64, 0),
        );
    }
    row(tr!("Network data", "Données réseau"), bytes(s.network));
    row(
        tr!("Pending updates", "Mises à jour en attente"),
        s.updates.to_string(),
    );
    if !r.culprits.is_empty() {
        lines.extend([
            String::new(),
            format!(
                "## {}",
                tr!(
                    "Most often involved in slowdowns",
                    "Le plus souvent en cause dans les ralentissements"
                )
            ),
            String::new(),
        ]);
        for c in &r.culprits {
            lines.push(format!(
                "- {} — {} · {}",
                c.name,
                slowdowns(c.slowdowns),
                hours(c.slowdown_ms)
            ));
        }
    }
    if !r.background.is_empty() {
        lines.extend([
            String::new(),
            format!(
                "## {}",
                tr!("Forced background work", "Arrière-plan imposé")
            ),
            String::new(),
        ]);
        if let Some(t) = &r.background_text {
            lines.extend([t.clone(), String::new()]);
        }
        for b in &r.background {
            let d = hours(b.ms);
            lines.push(format!(
                "- {} — {}",
                b.name,
                tr!(
                    format!("{} times · {d}", b.episodes),
                    format!("{} fois · {d}", b.episodes)
                )
            ));
        }
    }
    if !r.health.is_empty() {
        lines.extend([
            String::new(),
            format!("## {}", tr!("Health", "Santé")),
            String::new(),
        ]);
        for h in &r.health {
            let st = match h.status {
                Status::Good => tr!("Fine", "En ordre"),
                Status::Watch => tr!("To watch", "À surveiller"),
                Status::Problem => tr!("Problem", "Problème"),
            };
            lines.push(format!("- {} ({st}) — {}", h.title, h.summary));
        }
    }
    if !r.updates.is_empty() {
        lines.extend([
            String::new(),
            format!("## {}", tr!("Pending updates", "Mises à jour en attente")),
            String::new(),
        ]);
        for u in r.updates.iter().take(15) {
            let versions = if u.from.is_some() || u.to.is_some() {
                format!(
                    " {} → {}",
                    u.from.as_deref().unwrap_or("?"),
                    u.to.as_deref().unwrap_or("?")
                )
            } else {
                String::new()
            };
            let important = if u.important {
                format!(" ({})", tr!("Important", "Importante"))
            } else {
                String::new()
            };
            lines.push(format!("- {}{versions}{important}", u.name));
        }
    }
    if !r.recommendations.is_empty() {
        lines.extend([
            String::new(),
            format!("## {}", tr!("What to do", "Que faire")),
            String::new(),
        ]);
        for (i, x) in r.recommendations.iter().enumerate() {
            lines.push(format!("{}. **{}** — {}", i + 1, x.title, x.detail));
        }
    }
    lines.join("\n")
}

/// Activity, Timeline and Weekly report data for the AI assistant's context.
pub fn publish_context() {
    with(|p| {
        crate::assistant::context("activity", || serde_json::json!(events(&p.ctx)));
        if let Some(tl) = &p.timeline {
            crate::assistant::context("timeline", || serde_json::json!(tl));
        }
        if p.report.is_some() {
            crate::assistant::context("weekly", || serde_json::json!(p.report));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_point() {
        let t = [10, 20, 30];
        assert_eq!(nearest(&t, 0), 0);
        assert_eq!(nearest(&t, 24), 1);
        assert_eq!(nearest(&t, 26), 2);
        assert_eq!(nearest(&t, 99), 2);
    }

    #[test]
    fn filters_match_the_web_version() {
        let e = |kind, subject: Option<&str>, title: &str| Event {
            id: 1,
            at_ms: 0,
            kind,
            level: EventLevel::Info,
            title: title.into(),
            body: String::new(),
            subject: subject.map(Into::into),
            read: false,
            topic: None,
            quiet: false,
        };
        assert!(keep(&e(EventKind::Problem, None, ""), 1));
        assert!(keep(&e(EventKind::Report, None, ""), 2));
        assert!(keep(&e(EventKind::Action, None, "Updated Chrome"), 3));
        assert!(!keep(&e(EventKind::Action, None, "Ended Teams"), 3));
        assert!(keep(
            &e(EventKind::Problem, Some("bg-episode:defender:1"), ""),
            4
        ));
        assert!(keep(&e(EventKind::Action, Some("service:wuauserv"), ""), 5));
        assert!(keep(&e(EventKind::Ai, None, ""), 6));
    }
}
