//! Turns reports and service state into what the window shows. Lives on the
//! UI thread; only the page on screen is updated, and list models are patched
//! row by row (unchanged rows are not touched, so Slint redraws nothing).
//!
//! Astuce Slint : a `VecModel` notifies the view of each changed row; replacing
//! a whole model every second would make Slint rebuild every row instead.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use vigil_app::optimizer::{OptimizerState, OptimizerView};
use vigil_app::{identity, language, optimizer, storage, Ctx};
use vigil_core::i18n::{self, Lang, Preference};
use vigil_core::identity::{Location, SignState};
use vigil_core::model::{AppGroup, Category, HealthStatus, Severity};
use vigil_core::optimizer::{LeverKind, LiveSettings, Run, Trigger};
use vigil_core::{tr, Report};

use crate::chart::{self, nice_bytes_ceil};
use crate::fmt::{ago, bytes, pct, rate};
use crate::prefs::Prefs;
use crate::{
    AppRow, AppWindow, ChartSeries, Consumer, Field, InsightRow, Lever, MemApp, Metric, ProcRow,
    RunRow, Segment,
};

const HISTORY: usize = 400;
const SPARK: usize = 60;
const PROCS_SHOWN: usize = 15;
const INTERVALS: [u64; 4] = [1000, 1500, 3000, 5000];

thread_local! {
    static CONTROLLER: RefCell<Option<Controller>> = const { RefCell::new(None) };
}

/// One sample of the whole PC, plus the apps.
struct Point {
    t: u64,
    cpu: f64,
    mem_used: f64,
    mem_pct: f64,
    commit_pct: Option<f64>,
    disk: f64,
    net: f64,
}

/// What a chart shows, kept for its tooltips. 0–2: Apps; 3–4: Timeline.
#[derive(Default)]
pub(crate) struct ChartData {
    pub times: Vec<u64>,
    pub series: Vec<(String, Vec<Option<f64>>)>,
    pub top: f64,
    pub binary: bool,
    /// Values are per second (disk, network).
    pub per_second: bool,
    /// The tooltip names the moment ("today 14:32") rather than "5 min ago".
    pub clock: bool,
}

impl ChartData {
    fn format(&self, v: f64) -> String {
        if self.per_second {
            crate::fmt::rate(v as u64)
        } else if self.binary {
            bytes(v as u64)
        } else {
            pct(v, if v < 10.0 { 1 } else { 0 })
        }
    }
}

/// Hands a chart's data to the tooltips (the Timeline's charts).
pub(crate) fn set_chart(which: usize, data: ChartData) {
    with(|c| {
        if let Some(slot) = c.charts.get_mut(which) {
            *slot = data;
        }
    });
}

struct Models {
    metrics_a: Rc<VecModel<Metric>>,
    metrics_b: Rc<VecModel<Metric>>,
    consumers: Rc<VecModel<Consumer>>,
    insights: Rc<VecModel<InsightRow>>,
    all_insights: Rc<VecModel<InsightRow>>,
    apps: Rc<VecModel<AppRow>>,
    procs: Rc<VecModel<ProcRow>>,
    segments: Rc<VecModel<Segment>>,
    memory_top: Rc<VecModel<MemApp>>,
}

pub struct Controller {
    ctx: Ctx,
    ui: slint::Weak<AppWindow>,
    report: Option<Arc<Report>>,
    points: VecDeque<Point>,
    // Per app: [cpu %, memory, virtual, disk, network] for each point.
    app_hist: HashMap<String, VecDeque<Option<[f32; 5]>>>,
    order: Vec<String>,
    /// Unread count and report number when the "while you were away" banner
    /// was last written (it is rebuilt when either moves on).
    away_at: (usize, u32),
    reports: u32,
    slots: HashMap<String, i32>,
    flags: HashMap<String, String>,
    identity: Option<identity::AppIdentity>,
    identity_for: String,
    details: HashMap<u32, (Option<String>, String)>,
    details_pids: String,
    show_all_procs: bool,
    prefs: Prefs,
    charts: [ChartData; 5],
    last_run: Option<Run>,
    models: Models,
}

fn model<T: Clone + 'static>() -> Rc<VecModel<T>> {
    Rc::new(VecModel::default())
}

/// Patches a model to `rows`: changed rows only, unless the length changed.
fn sync<T: Clone + PartialEq + 'static>(m: &VecModel<T>, rows: Vec<T>) {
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

/// Patches the app list without reordering it: rows keep their place in the
/// model (only their `rank` changes), so the view can slide each row to its
/// new position. Gone apps are removed, new ones appended.
fn sync_apps(m: &VecModel<AppRow>, rows: Vec<AppRow>) {
    let wanted: HashSet<SharedString> = rows.iter().map(|r| r.key.clone()).collect();
    for i in (0..m.row_count()).rev() {
        if m.row_data(i).is_some_and(|r| !wanted.contains(&r.key)) {
            m.remove(i);
        }
    }
    let mut by_key: HashMap<SharedString, AppRow> =
        rows.into_iter().map(|r| (r.key.clone(), r)).collect();
    for i in 0..m.row_count() {
        let Some(old) = m.row_data(i) else { continue };
        if let Some(row) = by_key.remove(&old.key) {
            if row != old {
                m.set_row_data(i, row);
            }
        }
    }
    let mut rest: Vec<AppRow> = by_key.into_values().collect();
    rest.sort_by_key(|r| r.rank);
    for row in rest {
        m.push(row);
    }
}

fn ss(s: impl Into<SharedString>) -> SharedString {
    s.into()
}

fn category(c: Category) -> &'static str {
    match c {
        Category::Browser => "browser",
        Category::Communication => "communication",
        Category::Office => "office",
        Category::Development => "development",
        Category::Media => "media",
        Category::Security => "security",
        Category::System => "system",
        Category::Background => "background",
        Category::Other => "other",
    }
}

fn category_label(c: Category) -> &'static str {
    match c {
        Category::Browser => tr!("browser", "navigateur"),
        Category::Communication => tr!("communication", "communication"),
        Category::Office => tr!("office", "bureautique"),
        Category::Development => tr!("development", "développement"),
        Category::Media => tr!("media", "multimédia"),
        Category::Security => tr!("security", "sécurité"),
        Category::System => tr!("system", "système"),
        Category::Background => tr!("background", "arrière-plan"),
        Category::Other => tr!("other", "autre"),
    }
}

fn level(value: f64, busy: f64, hot: f64) -> i32 {
    if value >= hot {
        2
    } else if value >= busy {
        1
    } else {
        0
    }
}

fn chip(level: i32) -> &'static str {
    match level {
        2 => tr!("Strained", "Saturé"),
        1 => tr!("Busy", "Chargé"),
        _ => "",
    }
}

/// The value an app is sorted and charted by: 0 memory, 1 CPU, 2 virtual, 3 disk, 4 network.
fn metric(a: &AppGroup, sort: i32, per_app_net: bool) -> f64 {
    match sort {
        1 => a.cpu as f64,
        2 => a.virtual_memory as f64,
        3 => (a.disk_read + a.disk_write) as f64,
        4 if per_app_net => a.net.total() as f64,
        4 => a.net.connections as f64,
        _ => a.memory as f64,
    }
}

impl Controller {
    fn new(ctx: Ctx, ui: &AppWindow) -> Self {
        let models = Models {
            metrics_a: model(),
            metrics_b: model(),
            consumers: model(),
            insights: model(),
            all_insights: model(),
            apps: model(),
            procs: model(),
            segments: model(),
            memory_top: model(),
        };
        ui.set_metrics_a(ModelRc::from(models.metrics_a.clone()));
        ui.set_metrics_b(ModelRc::from(models.metrics_b.clone()));
        ui.set_consumers(ModelRc::from(models.consumers.clone()));
        ui.set_insights(ModelRc::from(models.insights.clone()));
        ui.set_all_insights(ModelRc::from(models.all_insights.clone()));
        ui.set_apps(ModelRc::from(models.apps.clone()));
        ui.set_procs(ModelRc::from(models.procs.clone()));
        ui.set_segments(ModelRc::from(models.segments.clone()));
        ui.set_memory_top(ModelRc::from(models.memory_top.clone()));
        let prefs = Prefs::load(&crate::platform::data_dir());
        ui.set_w_name(prefs.widths[0]);
        ui.set_w_pid(prefs.widths[1]);
        ui.set_w_cpu(prefs.widths[2]);
        ui.set_w_mem(prefs.widths[3]);
        ui.set_w_net(prefs.widths[4]);
        ui.set_proc_sort(prefs.proc_sort);
        ui.set_proc_desc(prefs.proc_desc);
        Self {
            ctx,
            ui: ui.as_weak(),
            report: None,
            points: VecDeque::with_capacity(HISTORY),
            app_hist: HashMap::new(),
            order: Vec::new(),
            away_at: (usize::MAX, 0),
            reports: 0,
            slots: HashMap::new(),
            flags: HashMap::new(),
            identity: None,
            identity_for: String::new(),
            details: HashMap::new(),
            details_pids: String::new(),
            show_all_procs: false,
            prefs,
            charts: Default::default(),
            last_run: None,
            models,
        }
    }

    // ---------- history ----------

    fn record(&mut self, r: &Report) {
        let m = &r.snapshot.memory;
        let disk: u64 = r
            .snapshot
            .apps
            .iter()
            .map(|a| a.disk_read + a.disk_write)
            .sum();
        if self.points.len() == HISTORY {
            self.points.pop_front();
        }
        self.points.push_back(Point {
            t: r.snapshot.timestamp_ms,
            cpu: r.snapshot.cpu.usage as f64,
            mem_used: m.used as f64,
            mem_pct: m.used_percent(),
            commit_pct: m.commit_percent(),
            disk: disk as f64,
            net: (r.snapshot.network.received + r.snapshot.network.sent) as f64,
        });
        let present: HashSet<&str> = r.snapshot.apps.iter().map(|a| a.key.as_str()).collect();
        let n = self.points.len();
        for a in &r.snapshot.apps {
            let ring = self.app_hist.entry(a.key.clone()).or_insert_with(|| {
                let mut d = VecDeque::with_capacity(HISTORY);
                d.resize(n.saturating_sub(1), None);
                d
            });
            if ring.len() == HISTORY {
                ring.pop_front();
            }
            ring.push_back(Some([
                a.cpu,
                a.memory as f32,
                a.virtual_memory as f32,
                (a.disk_read + a.disk_write) as f32,
                if r.snapshot.network.per_app {
                    a.net.total() as f32
                } else {
                    a.net.connections as f32
                },
            ]));
        }
        // Apps gone: a gap, then forgotten once out of the window.
        self.app_hist.retain(|k, ring| {
            if !present.contains(k.as_str()) {
                if ring.len() == HISTORY {
                    ring.pop_front();
                }
                ring.push_back(None);
            }
            ring.iter().any(Option::is_some)
        });
    }

    fn app_series(&self, key: &str, idx: usize) -> Vec<Option<f64>> {
        let n = self.points.len();
        let mut out = vec![None; n];
        if let Some(ring) = self.app_hist.get(key) {
            let offset = n.saturating_sub(ring.len());
            for (i, v) in ring.iter().enumerate() {
                if let (Some(slot), Some(v)) = (out.get_mut(offset + i), v) {
                    *slot = Some(v[idx] as f64);
                }
            }
        }
        out
    }

    fn spark(&self, f: impl Fn(&Point) -> Option<f64>, top: Option<f64>) -> String {
        let start = self.points.len().saturating_sub(SPARK);
        let values: Vec<Option<f64>> = self.points.iter().skip(start).map(f).collect();
        let max = values.iter().flatten().fold(0.0f64, |a, b| a.max(*b));
        let top = top.unwrap_or_else(|| chart::nice_ceil(max * 1.15).max(1.0));
        chart::path(&values, top)
    }

    fn spark_dashed(&self, f: impl Fn(&Point) -> Option<f64>, top: f64) -> String {
        let start = self.points.len().saturating_sub(SPARK);
        let values: Vec<Option<f64>> = self.points.iter().skip(start).map(f).collect();
        chart::dashed_path(&values, top, 14.0, 10.0)
    }

    // ---------- every report ----------

    fn on_report(&mut self, ui: &AppWindow, r: Arc<Report>) {
        self.record(&r);
        self.report = Some(r.clone());
        ui.set_status(match r.health.status {
            HealthStatus::Good => 0,
            HealthStatus::Busy => 1,
            HealthStatus::Strained => 2,
        });
        ui.set_live(true);
        ui.set_live_label(ss(tr!("Live", "En direct")));
        let unread = crate::pages::unread(&self.ctx);
        ui.set_unread(unread as i32);
        ui.set_alerts(
            r.insights
                .iter()
                .filter(|i| i.severity != Severity::Info)
                .count() as i32,
        );
        self.reports = self.reports.wrapping_add(1);
        if unread != self.away_at.0 || self.reports.wrapping_sub(self.away_at.1) >= 20 {
            self.away_at = (unread, self.reports);
            self.away(ui, unread);
        }
        match ui.get_view().as_str() {
            "overview" => self.overview(ui, &r),
            "apps" => self.apps(ui, &r),
            "memory" => self.memory(ui, &r),
            "insights" => self.all_insights(&r),
            _ => {}
        }
    }

    /// "12 events while you were away — 4 problems", and the latest one.
    fn away(&self, ui: &AppWindow, unread: usize) {
        ui.set_away_count(unread as i32);
        if unread == 0 {
            return;
        }
        let events = crate::pages::events(&self.ctx);
        let fresh: Vec<_> = events.iter().filter(|e| !e.read).collect();
        let problems = fresh
            .iter()
            .filter(|e| e.kind == vigil_core::journal::EventKind::Problem)
            .count();
        let mut title = if unread > 1 {
            tr!(
                format!("{unread} things happened while you were away"),
                format!("{unread} événements pendant votre absence")
            )
        } else {
            tr!(
                "1 thing happened while you were away",
                "1 événement pendant votre absence"
            )
            .to_owned()
        };
        if problems > 0 {
            let s = if problems > 1 { "s" } else { "" };
            title += &tr!(
                format!(" — {problems} problem{s}"),
                format!(" — dont {problems} problème{s}")
            );
        }
        ui.set_away_title(ss(title));
        ui.set_away_latest(ss(match fresh.last() {
            Some(e) => {
                let when = ago(vigil_core_now().saturating_sub(e.at_ms));
                tr!(
                    format!("Latest: {} ({when})", e.title),
                    format!("Dernier\u{a0}: {} ({when})", e.title)
                )
            }
            None => String::new(),
        }));
    }

    fn refresh(&mut self, ui: &AppWindow) {
        if let Some(r) = self.report.clone() {
            match ui.get_view().as_str() {
                "overview" => self.overview(ui, &r),
                "apps" => self.apps(ui, &r),
                "memory" => self.memory(ui, &r),
                "insights" => self.all_insights(&r),
                _ => {}
            }
        }
    }

    // ---------- overview ----------

    fn overview(&mut self, ui: &AppWindow, r: &Report) {
        let s = &r.snapshot;
        let m = &s.memory;
        ui.set_headline(ss(&r.health.headline));
        ui.set_subline(ss(&r.health.subline));
        let uptime_h = s.uptime_secs / 3600;
        ui.set_meta(ss(format!(
            "{} · {} · {} · {}",
            s.machine.host_name,
            s.machine.os_name,
            s.machine.cpu_brand,
            tr!(
                format!("up for {} d {} h", uptime_h / 24, uptime_h % 24),
                format!(
                    "allumé depuis {}\u{a0}j {}\u{a0}h",
                    uptime_h / 24,
                    uptime_h % 24
                )
            )
        )));

        let cpu = s.cpu.usage as f64;
        let busy_cores = s.cpu.per_core.iter().filter(|c| **c >= 50.0).count();
        let cores = s.cpu.per_core.len();
        let cpu_level = level(cpu, 60.0, 85.0);
        let mem_pct = m.used_percent();
        let mem_level = level(mem_pct, 80.0, 90.0);
        let mut a = vec![
            Metric {
                key: ss("cpu"),
                title: ss(tr!("Processor", "Processeur")),
                figure: ss(pct(cpu, 0)),
                line1: ss(tr!(
                    format!("{busy_cores} of {cores} cores are busy at more than half."),
                    format!("{busy_cores} cœurs sur {cores} sont occupés à plus de la moitié.")
                )),
                line2: ss(""),
                gauge: (cpu / 100.0) as f32,
                tone: cpu_level,
                chip: ss(chip(cpu_level)),
                spark: ss(self.spark(|p| Some(p.cpu), Some(100.0))),
                spark_line: SharedString::default(),
                help: ss(tr!("How hard the processor is working right now. Sustained values above 80% make everything feel slow.", "L'effort que fournit le processeur en ce moment. Au-delà de 80\u{202f}% pendant longtemps, tout semble lent.")),
            },
            Metric {
                key: ss("memory"),
                title: ss(tr!("Physical memory", "Mémoire physique")),
                figure: ss(pct(mem_pct, 0)),
                line1: ss(tr!(
                    format!("{} used of {}", bytes(m.used), bytes(m.total)),
                    format!("{} utilisés sur {}", bytes(m.used), bytes(m.total))
                )),
                line2: ss(tr!(
                    format!("{} available", bytes(m.available)),
                    format!("{} disponibles", bytes(m.available))
                )),
                gauge: (mem_pct / 100.0) as f32,
                tone: mem_level,
                chip: ss(chip(mem_level)),
                spark: ss(self.spark(|p| Some(p.mem_pct), Some(100.0))),
                spark_line: SharedString::default(),
                help: ss(tr!("RAM: the fast memory apps use for what they are working on. Above ~85%, Windows starts pushing data to the disk.", "La mémoire vive\u{a0}: la mémoire rapide où les applications gardent ce sur quoi elles travaillent. Au-delà d'environ 85\u{202f}%, Windows commence à déplacer des données sur le disque.")),
            },
        ];
        if let Some(c) = &m.commit {
            let cp = m.commit_percent().unwrap_or(0.0);
            let l = level(cp, 80.0, 90.0);
            a.push(Metric {
                key: ss("commit"),
                title: ss(tr!("Virtual memory", "Mémoire virtuelle")),
                figure: ss(pct(cp, 0)),
                line1: ss(tr!(
                    format!("{} reserved", bytes(c.total)),
                    format!("{} réservés", bytes(c.total))
                )),
                line2: ss(tr!(
                    format!("limit {}", bytes(c.limit)),
                    format!("limite {}", bytes(c.limit))
                )),
                gauge: (cp / 100.0) as f32,
                tone: l,
                chip: ss(chip(l)),
                spark: ss(self.spark(|p| p.commit_pct, Some(100.0))),
                // Dashed, like the web version: reserved, not used.
                spark_line: ss(self.spark_dashed(|p| p.commit_pct, 100.0)),
                help: ss(tr!("Memory apps have reserved (RAM + page file). If it reaches the limit, apps crash or refuse to open.", "La mémoire réservée par les applications (mémoire vive + fichier d'échange). Si elle atteint la limite, des applications plantent ou refusent de s'ouvrir.")),
            });
        }
        let busiest = |f: &dyn Fn(&AppGroup) -> u64| {
            s.apps
                .iter()
                .filter(|a| f(a) > 0)
                .max_by_key(|a| f(a))
                .map(|a| a.display_name.clone())
        };
        let disk_read: u64 = s.apps.iter().map(|a| a.disk_read).sum();
        let disk_write: u64 = s.apps.iter().map(|a| a.disk_write).sum();
        let net = &s.network;
        let b = vec![
            Metric {
                key: ss("disk"),
                title: ss(tr!("Disk activity", "Activité du disque")),
                figure: ss(format!("{}/s", bytes(disk_read + disk_write))),
                line1: ss(tr!(
                    format!("{} read · {} written", rate(disk_read), rate(disk_write)),
                    format!("{} lus · {} écrits", rate(disk_read), rate(disk_write))
                )),
                line2: ss(match busiest(&|a| a.disk_read + a.disk_write) {
                    Some(n) => tr!(format!("Busiest: {n}"), format!("Le plus actif\u{a0}: {n}")),
                    None => tr!("Quiet".to_owned(), "Calme".to_owned()),
                }),
                gauge: -1.0,
                tone: 0,
                chip: ss(""),
                spark: ss(self.spark(|p| Some(p.disk), None)),
                spark_line: SharedString::default(),
                help: ss(tr!("Data apps read from and write to your drives each second. Long bursts make apps slow to open and save.", "Les données que les applications lisent et écrivent sur vos disques chaque seconde. Les longues rafales ralentissent l'ouverture et l'enregistrement.")),
            },
            Metric {
                key: ss("net"),
                title: ss(tr!("Network", "Réseau")),
                figure: ss(format!("{}/s", bytes(net.received + net.sent))),
                line1: ss(tr!(
                    format!("{} received · {} sent", rate(net.received), rate(net.sent)),
                    format!("{} reçus · {} envoyés", rate(net.received), rate(net.sent))
                )),
                line2: ss(if net.per_app {
                    match busiest(&|a| a.net.total()) {
                        Some(n) => {
                            tr!(format!("Busiest: {n}"), format!("Le plus actif\u{a0}: {n}"))
                        }
                        None => tr!("Quiet".to_owned(), "Calme".to_owned()),
                    }
                } else {
                    String::new()
                }),
                gauge: -1.0,
                tone: 0,
                chip: ss(""),
                spark: ss(self.spark(|p| Some(p.net), None)),
                spark_line: SharedString::default(),
                help: ss(tr!("Data received and sent each second by the whole PC (Internet and local network), and the app using it most.", "Les données reçues et envoyées chaque seconde par tout le PC (Internet et réseau local), et l'application qui en utilise le plus.")),
            },
        ];
        sync(&self.models.metrics_a, a);
        sync(&self.models.metrics_b, b);

        let mut top: Vec<&AppGroup> = s.apps.iter().collect();
        top.sort_by_key(|a| std::cmp::Reverse(a.memory + (a.cpu as u64) * (m.total / 200).max(1)));
        let consumers = top
            .iter()
            .take(5)
            .map(|a| {
                let mp = if m.total > 0 {
                    a.memory as f64 * 100.0 / m.total as f64
                } else {
                    0.0
                };
                Consumer {
                    key: ss(&a.key),
                    name: ss(&a.display_name),
                    category: ss(category(a.category)),
                    figures: ss(tr!(
                        format!(
                            "{} · {} of the processor",
                            bytes(a.memory),
                            pct(a.cpu as f64, 0)
                        ),
                        format!(
                            "{} · {} du processeur",
                            bytes(a.memory),
                            pct(a.cpu as f64, 0)
                        )
                    )),
                    summary: ss(&a.summary),
                    mem: (mp * 2.0 / 100.0).min(1.0) as f32,
                    cpu: (a.cpu as f64 * 2.0 / 100.0).min(1.0) as f32,
                }
            })
            .collect();
        sync(&self.models.consumers, consumers);

        let insights = sorted_insights(r).take(4).map(insight_row).collect();
        sync(&self.models.insights, insights);
    }

    /// The Insights page: every insight (the model is only patched where a
    /// row changed, see `sync`).
    fn all_insights(&mut self, r: &Report) {
        let rows = sorted_insights(r).map(insight_row).collect();
        sync(&self.models.all_insights, rows);
    }

    // ---------- apps ----------

    fn apps(&mut self, ui: &AppWindow, r: &Report) {
        let s = &r.snapshot;
        let per_app = s.network.per_app;
        let sort = ui.get_apps_sort();
        let filter = ui.get_apps_filter();
        let query = ui.get_apps_query().to_lowercase();
        let paused = ui.get_apps_paused();
        let procs: usize = s.apps.iter().map(|a| a.process_count).sum();
        ui.set_apps_intro(ss(tr!(
            format!(
                "{} apps running, {} processes. Click a row to see what it is and the processes it is made of.",
                s.apps.len(),
                procs
            ),
            format!(
                "{} applications en cours, soit {} processus. Cliquez sur une ligne pour savoir de quoi il s'agit et voir les processus qui la composent.",
                s.apps.len(),
                procs
            )
        )));

        let mut apps: Vec<&AppGroup> = s
            .apps
            .iter()
            .filter(|a| match filter {
                1 => a.background.is_none(),
                2 => a.background.is_some(),
                _ => true,
            })
            .filter(|a| query.is_empty() || a.display_name.to_lowercase().contains(&query))
            .collect();
        if paused {
            // Sorting paused: the previous order stays, newcomers go last.
            let pos: HashMap<&str, usize> = self
                .order
                .iter()
                .enumerate()
                .map(|(i, k)| (k.as_str(), i))
                .collect();
            apps.sort_by_key(|a| pos.get(a.key.as_str()).copied().unwrap_or(usize::MAX));
        } else {
            apps.sort_by(|a, b| metric(b, sort, per_app).total_cmp(&metric(a, sort, per_app)));
        }
        self.order = apps.iter().map(|a| a.key.clone()).collect();

        // Stable colour slots for the four apps in the chart.
        let charted: Vec<&str> = apps
            .iter()
            .filter(|a| metric(a, sort, per_app) > 0.0)
            .take(4)
            .map(|a| a.key.as_str())
            .collect();
        self.slots.retain(|k, _| charted.contains(&k.as_str()));
        for k in &charted {
            if !self.slots.contains_key(*k) {
                let used: HashSet<i32> = self.slots.values().copied().collect();
                if let Some(free) = (1..=4).find(|s| !used.contains(s)) {
                    self.slots.insert((*k).to_owned(), free);
                }
            }
        }

        let max = apps
            .iter()
            .map(|a| metric(a, sort, per_app))
            .fold(0.0, f64::max)
            .max(1.0);
        let net_cell = |a: &AppGroup| {
            if per_app {
                rate(a.net.total())
            } else if a.net.connections > 0 {
                tr!(
                    format!("{} conn.", a.net.connections),
                    format!("{} conn.", a.net.connections)
                )
            } else {
                "—".into()
            }
        };
        let rows: Vec<AppRow> = apps
            .iter()
            .enumerate()
            .map(|(rank, a)| AppRow {
                rank: rank as i32,
                managed: a.background.is_some_and(|b| b.is_managed()),
                key: ss(&a.key),
                name: ss(&a.display_name),
                category: ss(category(a.category)),
                count: a.process_count as i32,
                cpu: ss(pct(a.cpu as f64, 1)),
                mem: ss(bytes(a.memory)),
                virt: ss(bytes(a.virtual_memory)),
                disk: ss(rate(a.disk_read + a.disk_write)),
                net: ss(net_cell(a)),
                bar: (metric(a, sort, per_app) / max) as f32,
                slot: self.slots.get(&a.key).copied().unwrap_or(0),
                background: ss(match &a.background {
                    Some(b) if b.is_managed() => b.activity.name().to_owned(),
                    Some(_) => tr!("Background", "Arrière-plan").to_owned(),
                    None => String::new(),
                }),
                caution: self.flags.contains_key(&a.key),
            })
            .collect();
        let expanded = ui.get_expanded();
        ui.set_expanded_rank(
            rows.iter()
                .find(|r| r.key == expanded)
                .map(|r| r.rank)
                .unwrap_or(-1),
        );
        sync_apps(&self.models.apps, rows);

        let busy = s
            .apps
            .iter()
            .filter_map(|a| {
                a.background
                    .as_ref()
                    .filter(|b| b.is_managed())
                    .map(|b| (a, b))
            })
            .max_by(|x, y| x.0.cpu.total_cmp(&y.0.cpu));
        ui.set_background_banner(ss(match busy {
            Some((a, b)) if a.cpu >= 25.0 => tr!(
                format!("A task running in the background is slowing the PC: {} uses {} of the processor.", b.label(), pct(a.cpu as f64, 0)),
                format!("Une tâche en arrière-plan ralentit le PC\u{a0}: {} utilise {} du processeur.", b.label(), pct(a.cpu as f64, 0))
            ),
            _ => String::new(),
        }));

        // The chart: the four leaders and the whole PC, for the chosen measure.
        let idx = [1usize, 0, 2, 3, 4][sort.clamp(0, 4) as usize];
        let mut series: Vec<(String, Vec<Option<f64>>, i32)> = charted
            .iter()
            .map(|k| {
                let name = s
                    .apps
                    .iter()
                    .find(|a| a.key == *k)
                    .map(|a| a.display_name.clone())
                    .unwrap_or_default();
                (
                    name,
                    self.app_series(k, idx),
                    self.slots.get(*k).copied().unwrap_or(0),
                )
            })
            .collect();
        let whole: Vec<Option<f64>> = self
            .points
            .iter()
            .map(|p| match sort {
                1 => Some(p.cpu),
                0 => Some(p.mem_used),
                3 => Some(p.disk),
                4 if per_app => Some(p.net),
                _ => None,
            })
            .collect();
        if whole.iter().any(Option::is_some) {
            series.push((tr!("Whole PC", "Tout le PC").to_owned(), whole, 0));
        }
        let binary = sort != 1 && !(sort == 4 && !per_app);
        let max_v = series
            .iter()
            .flat_map(|s| s.1.iter().flatten())
            .fold(0.0f64, |a, b| a.max(*b));
        let top = if sort == 1 {
            100.0
        } else if binary {
            nice_bytes_ceil(max_v * 1.1)
        } else {
            chart::nice_ceil(max_v * 1.1)
        };
        let measure = [
            tr!("memory", "mémoire"),
            tr!("processor", "processeur"),
            tr!("virtual memory", "mémoire virtuelle"),
            tr!("disk", "disque"),
            tr!("network", "réseau"),
        ][sort.clamp(0, 4) as usize];
        ui.set_chart_title(ss(tr!(
            format!("Use of the {measure} over time"),
            format!(
                "Utilisation {} dans le temps",
                if sort == 1 || sort == 3 || sort == 4 {
                    format!("du {measure}")
                } else {
                    format!("de la {measure}")
                }
            )
        )));
        self.set_chart(ui, 0, series, top, binary);

        self.detail(ui, r);
    }

    fn set_chart(
        &mut self,
        ui: &AppWindow,
        which: usize,
        series: Vec<(String, Vec<Option<f64>>, i32)>,
        top: f64,
        binary: bool,
    ) {
        let times: Vec<u64> = self.points.iter().map(|p| p.t).collect();
        let data = ChartData {
            times,
            series: series
                .iter()
                .map(|(l, v, _)| (l.clone(), v.clone()))
                .collect(),
            top,
            binary,
            ..Default::default()
        };
        let theme = ui.global::<crate::Theme>();
        let slot_color = |slot: i32| match slot {
            1 => theme.get_series_1(),
            2 => theme.get_series_2(),
            3 => theme.get_series_3(),
            4 => theme.get_series_4(),
            _ => theme.get_series_total(),
        };
        let model: Vec<ChartSeries> = series
            .iter()
            .map(|(label, values, slot)| ChartSeries {
                path: ss(chart::path(values, top)),
                color: slot_color(*slot),
                label: ss(label),
                last_y: values
                    .last()
                    .copied()
                    .flatten()
                    .map(|v| chart::y(v, top))
                    .unwrap_or(-1.0),
                faint: false,
                dashed: false,
            })
            .collect();
        let ticks: Vec<SharedString> = chart::ticks(top, |v| data.format(v))
            .into_iter()
            .map(ss)
            .collect();
        let n = self.points.len();
        ui.set_chart_points(n as i32);
        let span = match (self.points.front(), self.points.back()) {
            (Some(a), Some(b)) => b.t.saturating_sub(a.t),
            _ => 0,
        };
        ui.set_chart_left(ss(ago(span)));
        let m = ModelRc::new(VecModel::from(model));
        let t = ModelRc::new(VecModel::from(ticks));
        match which {
            0 => {
                ui.set_chart(m);
                ui.set_chart_ticks(t);
            }
            1 => {
                ui.set_d_cpu(m);
                ui.set_d_cpu_ticks(t);
            }
            _ => {
                ui.set_d_mem(m);
                ui.set_d_mem_ticks(t);
            }
        }
        self.charts[which] = data;
    }

    fn detail(&mut self, ui: &AppWindow, r: &Report) {
        let key = ui.get_expanded().to_string();
        let Some(app) = r.snapshot.apps.iter().find(|a| a.key == key) else {
            if self.models.procs.row_count() > 0 {
                self.models.procs.set_vec(Vec::new());
            }
            return;
        };
        let total = r.snapshot.memory.total.max(1);
        ui.set_d_name(ss(&app.display_name));
        ui.set_d_count(app.process_count as i32);
        ui.set_d_summary(ss(&app.summary));
        ui.set_d_share(ss(tr!(
            format!(
                "{} of your RAM · category: {}",
                pct(app.memory as f64 * 100.0 / total as f64, 1),
                category_label(app.category)
            ),
            format!(
                "{} de votre mémoire vive · catégorie\u{a0}: {}",
                pct(app.memory as f64 * 100.0 / total as f64, 1),
                category_label(app.category)
            )
        )));
        if self.identity_for != key {
            self.identity_for = key.clone();
            self.identity = None;
            self.show_all_procs = false;
            self.load_identity(key.clone(), false);
        }
        self.identity_view(ui, app);

        // Per-app charts against the whole PC.
        let cpu = vec![
            (app.display_name.clone(), self.app_series(&key, 0), 1),
            (
                tr!("Whole PC", "Tout le PC").to_owned(),
                self.points.iter().map(|p| Some(p.cpu)).collect(),
                0,
            ),
        ];
        self.set_chart(ui, 1, cpu, 100.0, false);
        let whole_mem: Vec<Option<f64>> = self.points.iter().map(|p| Some(p.mem_used)).collect();
        let max = whole_mem.iter().flatten().fold(0.0f64, |a, b| a.max(*b));
        let mem = vec![
            (app.display_name.clone(), self.app_series(&key, 1), 3),
            (tr!("Whole PC", "Tout le PC").to_owned(), whole_mem, 0),
        ];
        self.set_chart(ui, 2, mem, nice_bytes_ceil(max * 1.1), true);

        // Processes: paths and command lines fetched once per set of PIDs.
        let pids: Vec<u32> = app.processes.iter().map(|p| p.pid).collect();
        let pid_key = pids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        if pid_key != self.details_pids {
            self.details_pids = pid_key;
            self.details = vigil_app::process_details(&self.ctx, &pids)
                .into_iter()
                .map(|d| (d.pid, (d.exe, d.command_line)))
                .collect();
        }
        let mut list: Vec<&vigil_core::model::ProcessInfo> = app.processes.iter().collect();
        let sort = self.prefs.proc_sort;
        let desc = self.prefs.proc_desc;
        let per_app = r.snapshot.network.per_app;
        if sort >= 0 {
            list.sort_by(|a, b| {
                let o = match sort {
                    0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    1 => a.pid.cmp(&b.pid),
                    2 => a.cpu.total_cmp(&b.cpu),
                    3 => a.memory.cmp(&b.memory),
                    _ => {
                        if per_app {
                            a.net.total().cmp(&b.net.total())
                        } else {
                            a.net.connections.cmp(&b.net.connections)
                        }
                    }
                };
                if desc { o.reverse() } else { o }.then(a.pid.cmp(&b.pid))
            });
        }
        let hidden = if self.show_all_procs {
            0
        } else {
            list.len().saturating_sub(PROCS_SHOWN)
        };
        let children: HashSet<u32> = app.processes.iter().filter_map(|p| p.parent_pid).collect();
        let rows: Vec<ProcRow> = list
            .iter()
            .take(if self.show_all_procs {
                usize::MAX
            } else {
                PROCS_SHOWN
            })
            .map(|p| {
                let (exe, cmd) = self.details.get(&p.pid).cloned().unwrap_or_default();
                // The view indents by depth in tree order. An interpreter says
                // nothing by itself: name its script too.
                let name = match vigil_core::scripts::script_of(&p.name, &cmd).and_then(|s| s.file)
                {
                    Some(file) => format!("{} · {file}", p.name),
                    None => p.name.clone(),
                };
                ProcRow {
                    pid: p.pid as i32,
                    name: ss(name),
                    depth: p.depth as i32,
                    cpu: ss(pct(p.cpu as f64, 1)),
                    mem: ss(bytes(p.memory)),
                    net: ss(if per_app {
                        rate(p.net.total())
                    } else if p.net.connections > 0 {
                        p.net.connections.to_string()
                    } else {
                        "—".into()
                    }),
                    cmd: ss(if cmd.is_empty() {
                        "—".to_owned()
                    } else {
                        cmd
                    }),
                    tip: ss(exe.unwrap_or_default()),
                    has_children: children.contains(&p.pid),
                }
            })
            .collect();
        sync(&self.models.procs, rows);
        ui.set_procs_hidden(hidden as i32);
    }

    fn identity_view(&self, ui: &AppWindow, app: &AppGroup) {
        let Some(id) = &self.identity else {
            ui.set_d_identity(ss(app.description.clone().unwrap_or_else(|| {
                tr!("Looking up what this is…", "Recherche de ce que c'est…").to_owned()
            })));
            ui.set_d_caution(ss(""));
            ui.set_d_fields(ModelRc::default());
            ui.set_d_tip(ss(app.tip.clone().unwrap_or_default()));
            ui.set_d_online(ss(""));
            ui.set_d_online_available(false);
            return;
        };
        ui.set_d_identity(ss(&id.synthesis));
        ui.set_d_caution(ss(id
            .caution
            .as_ref()
            .map(|c| format!("{} {}", c.reason, c.advice))
            .unwrap_or_default()));
        ui.set_d_tip(ss(app.tip.clone().unwrap_or_default()));
        let mut fields = Vec::new();
        if let Some(f) = &id.facts {
            let v = &f.version;
            if let Some(c) = v
                .company
                .clone()
                .or_else(|| f.installed.as_ref().and_then(|i| i.publisher.clone()))
            {
                fields.push(Field {
                    label: ss(tr!("Publisher", "Éditeur")),
                    value: ss(c),
                });
            }
            if let Some(p) = &v.product {
                fields.push(Field {
                    label: ss(tr!("Product", "Produit")),
                    value: ss(p),
                });
            }
            if let Some(ver) = &v.version {
                fields.push(Field {
                    label: ss(tr!("Version", "Version")),
                    value: ss(ver),
                });
            }
            let sig = match f.signature.state {
                SignState::Signed => match &f.signature.signer {
                    Some(s) => tr!(format!("Signed by {s}"), format!("Signé par {s}")),
                    None => tr!("Signed".to_owned(), "Signé".to_owned()),
                },
                SignState::Unsigned => tr!("Not signed".to_owned(), "Non signé".to_owned()),
                SignState::Invalid => tr!(
                    "Invalid signature (changed after signing)".to_owned(),
                    "Signature invalide (modifié après signature)".to_owned()
                ),
                SignState::Unknown => tr!("Couldn't check".to_owned(), "Non vérifiée".to_owned()),
            };
            fields.push(Field {
                label: ss(tr!("Signature", "Signature")),
                value: ss(sig),
            });
            let loc = match f.location {
                Location::Windows => tr!("Windows folder", "Dossier de Windows"),
                Location::ProgramFiles => tr!("Program Files", "Program Files"),
                Location::UserPrograms => tr!("Your programs folder", "Vos programmes"),
                Location::AppData => tr!("AppData", "AppData"),
                Location::Temp => tr!("Temporary folder", "Dossier temporaire"),
                Location::Downloads => tr!("Downloads", "Téléchargements"),
                Location::Removable => tr!("Removable drive", "Lecteur amovible"),
                Location::Other => tr!("Elsewhere", "Ailleurs"),
            };
            fields.push(Field {
                label: ss(tr!("Location", "Emplacement")),
                value: ss(format!("{loc} · {}", f.path)),
            });
            if let Some(i) = &f.installed {
                fields.push(Field {
                    label: ss(tr!("Installed as", "Installé comme")),
                    value: ss(&i.name),
                });
            }
        }
        ui.set_d_fields(ModelRc::new(VecModel::from(fields)));
        let online = id.online.as_ref().filter(|o| o.found).map(|o| {
            let text = o
                .extract
                .clone()
                .or_else(|| o.description.clone())
                .unwrap_or_default();
            match &o.source {
                Some(src) => format!("{text} ({src})"),
                None => text,
            }
        });
        ui.set_d_online(ss(online.unwrap_or_default()));
        ui.set_d_online_available(id.online.is_none() && id.online_query.is_some());
    }

    fn load_identity(&self, key: String, online: bool) {
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let result = if online {
                identity::app_identity_online(key.clone(), true, ctx).await
            } else {
                identity::app_identity(key.clone(), ctx).await
            };
            if let Ok(Some(id)) = result {
                let _ = ui.upgrade_in_event_loop(move |ui| {
                    with(|c| {
                        if c.identity_for == key {
                            c.identity = Some(id);
                            c.refresh(&ui);
                        }
                    });
                });
            }
        });
    }

    // ---------- memory ----------

    fn memory(&mut self, ui: &AppWindow, r: &Report) {
        let m = &r.snapshot.memory;
        let total = m.total.max(1) as f64;
        let used_pct = m.used_percent();
        ui.set_memory_intro(ss(tr!(
            format!(
                "You have {} of RAM, {} in use.",
                bytes(m.total),
                pct(used_pct, 0)
            ),
            format!(
                "Vous avez {} de mémoire vive, dont {} utilisés.",
                bytes(m.total),
                pct(used_pct, 0)
            )
        )));
        let kernel = m
            .commit
            .as_ref()
            .map(|c| c.kernel_paged + c.kernel_nonpaged)
            .unwrap_or(0)
            .min(m.used);
        let apps = m.used_by_apps.min(m.used.saturating_sub(kernel));
        let other = m.used.saturating_sub(apps + kernel);
        let parts = [
            ("apps", tr!("Apps", "Applications"), apps, tr!("Memory your apps are actively using (their working sets).", "La mémoire que vos applications utilisent activement (leurs plages de travail).")),
            ("kernel", tr!("Windows and drivers", "Windows et pilotes"), kernel, tr!("Memory used by Windows itself and by hardware drivers.", "La mémoire utilisée par Windows lui-même et par les pilotes du matériel.")),
            ("other", tr!("Other uses", "Autres utilisations"), other, tr!("Shared memory, compressed memory and the system's internal bookkeeping.", "Mémoire partagée, mémoire compressée et gestion interne du système.")),
            ("free", tr!("Available", "Disponible"), m.available, tr!("Ready for new tasks. Part of it may hold cached files, given back instantly when needed.", "Prête pour de nouvelles tâches. Une partie peut contenir des fichiers en cache, rendus aussitôt en cas de besoin.")),
        ];
        let mut start = 0.0f32;
        let segments = parts
            .iter()
            .map(|(key, label, v, help)| {
                let size = (*v as f64 / total) as f32;
                let seg = Segment {
                    key: ss(*key),
                    label: ss(*label),
                    value: ss(bytes(*v)),
                    help: ss(*help),
                    start,
                    size: size.min(1.0 - start).max(0.0),
                };
                start += size;
                seg
            })
            .collect();
        sync(&self.models.segments, segments);

        if let Some(c) = &m.commit {
            let cp = m.commit_percent().unwrap_or(0.0);
            ui.set_has_commit(true);
            ui.set_commit_fill((cp / 100.0) as f32);
            ui.set_commit_marker((m.total as f64 / c.limit.max(1) as f64).min(1.0) as f32);
            ui.set_commit_reserved(ss(tr!(
                format!("{} reserved", bytes(c.total)),
                format!("{} réservés", bytes(c.total))
            )));
            ui.set_commit_limit(ss(tr!(
                format!(
                    "RAM {} + page file {} = limit {}",
                    bytes(m.total),
                    bytes(c.limit.saturating_sub(m.total)),
                    bytes(c.limit)
                ),
                format!(
                    "Mémoire vive {} + fichier d'échange {} = limite {}",
                    bytes(m.total),
                    bytes(c.limit.saturating_sub(m.total)),
                    bytes(c.limit)
                )
            )));
            ui.set_commit_tone(level(cp, 80.0, 90.0));
            ui.set_commit_explain(ss(if cp >= 80.0 {
                tr!("Close to the limit. When it is reached, apps may fail to open or crash with \"out of memory\" errors. The marker shows the size of your RAM: whatever is reserved beyond it can only live in the page file.", "On approche de la limite. Si elle est atteinte, des applications risquent de ne pas s'ouvrir ou de planter avec des erreurs «\u{a0}mémoire insuffisante\u{a0}». Le repère indique la taille de votre mémoire vive\u{a0}: tout ce qui est réservé au-delà ne peut tenir que dans le fichier d'échange.")
            } else {
                tr!("Apps reserve memory ahead of time; this is what counts against the limit. The marker shows the size of your RAM.", "Les applications réservent de la mémoire à l'avance\u{a0}: c'est ce qui compte dans la limite. Le repère indique la taille de votre mémoire vive.")
            }));
        } else {
            ui.set_has_commit(false);
        }

        let mut top: Vec<&AppGroup> = r.snapshot.apps.iter().collect();
        top.sort_by_key(|a| std::cmp::Reverse(a.memory));
        top.truncate(10);
        let max = top
            .iter()
            .map(|a| a.memory.max(a.virtual_memory))
            .max()
            .unwrap_or(1)
            .max(1) as f32;
        let rows = top
            .iter()
            .map(|a| MemApp {
                name: ss(&a.display_name),
                category: ss(category(a.category)),
                figure: ss(bytes(a.memory)),
                phys: a.memory as f32 / max,
                virt: a.virtual_memory as f32 / max,
            })
            .collect();
        sync(&self.models.memory_top, rows);
        self.optimizer(ui);
    }

    fn optimizer(&self, ui: &AppWindow) {
        let view: OptimizerView =
            optimizer::optimizer_state(self.ctx.clone(), self.ctx.state::<OptimizerState>());
        crate::assistant::context("optimizer", || serde_json::json!(view));
        ui.set_opt_running(view.running);
        ui.set_opt_admin(view.elevated);
        if let Some(run) = &self.last_run {
            let after = run.after.unwrap_or(run.before);
            ui.set_opt_freed(ss(tr!(
                format!("{} freed", bytes(run.freed())),
                format!("{} libérés", bytes(run.freed()))
            )));
            ui.set_opt_change(ss(tr!(
                format!(
                    "Memory in use: {} → {}",
                    pct(run.before.used_pct(), 0),
                    pct(after.used_pct(), 0)
                ),
                format!(
                    "Mémoire utilisée\u{a0}: {} → {}",
                    pct(run.before.used_pct(), 0),
                    pct(after.used_pct(), 0)
                )
            )));
            ui.set_opt_before((run.before.used_pct() / 100.0) as f32);
            ui.set_opt_after((after.used_pct() / 100.0) as f32);
            let mut facts = vec![ss(tr!(
                format!(
                    "{} idle app{} lightened",
                    run.apps,
                    if run.apps == 1 { "" } else { "s" }
                ),
                format!(
                    "{} application{} inactive{} allégée{}",
                    run.apps,
                    plural(run.apps),
                    plural(run.apps),
                    plural(run.apps)
                )
            ))];
            if run.refused > 0 {
                facts.push(ss(tr!(
                    format!(
                        "{} process(es) refused (protected or administrator)",
                        run.refused
                    ),
                    format!(
                        "{} processus refusé{} (protégé ou administrateur)",
                        run.refused,
                        plural(run.refused)
                    )
                )));
            }
            if let Some(back) = run.came_back() {
                facts.push(ss(tr!(
                    format!("A few minutes later, apps had taken back {}.", bytes(back)),
                    format!(
                        "Quelques minutes plus tard, les applications avaient repris {}.",
                        bytes(back)
                    )
                )));
            }
            ui.set_opt_facts(ModelRc::new(VecModel::from(facts)));
        }
        let levers: Vec<Lever> = view
            .levers
            .iter()
            .map(|l| Lever {
                key: ss(&l.key),
                title: ss(&l.name),
                size: ss(bytes(l.memory)),
                detail: ss(match l.kind {
                    LeverKind::VirtualMachine => tr!("WSL and Docker keep their memory while they run, even idle.", "WSL et Docker gardent leur mémoire tant qu'ils tournent, même au repos.").to_owned(),
                    LeverKind::Leak => tr!("Its memory only grows: closing and reopening it gives everything back.", "Sa mémoire ne fait que grimper\u{a0}: la fermer puis la rouvrir lui fait tout rendre.").to_owned(),
                    LeverKind::IdleApp => tr!(
                        format!("Idle for {} min: closing it frees all it holds.", l.idle_ms / 60_000),
                        format!("Inactive depuis {}\u{a0}min\u{a0}: la fermer libère tout ce qu'elle occupe.", l.idle_ms / 60_000)
                    ),
                }),
                action: ss(match l.kind {
                    LeverKind::VirtualMachine => tr!("Stop WSL", "Arrêter WSL"),
                    _ => tr!("Close", "Fermer"),
                }),
                tone: match l.kind {
                    LeverKind::Leak => 1,
                    _ => 0,
                },
            })
            .collect();
        ui.set_levers(ModelRc::new(VecModel::from(levers)));
        let now = vigil_core_now();
        let runs: Vec<RunRow> = view
            .runs
            .iter()
            .rev()
            .take(8)
            .map(|r| RunRow {
                who: ss(match r.trigger {
                    Trigger::Manual => tr!("By you", "Par vous"),
                    Trigger::Live => tr!("Live mode", "Mode Live"),
                    Trigger::Own => "Vigil",
                }),
                live: r.trigger == Trigger::Live,
                text: ss(tr!(
                    format!("{} app(s) lightened · {} freed", r.apps, bytes(r.freed())),
                    format!(
                        "{} application{} allégée{} · {} libérés",
                        r.apps,
                        plural(r.apps),
                        plural(r.apps),
                        bytes(r.freed())
                    )
                )),
                back: ss(r
                    .came_back()
                    .map(|b| {
                        tr!(
                            format!("{} taken back since", bytes(b)),
                            format!("{} repris depuis", bytes(b))
                        )
                    })
                    .unwrap_or_default()),
                when: ss(ago(now.saturating_sub(r.at_ms))),
            })
            .collect();
        ui.set_runs(ModelRc::new(VecModel::from(runs)));
    }
}

fn plural(n: u32) -> &'static str {
    if n > 1 {
        "s"
    } else {
        ""
    }
}

fn vigil_core_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

fn with<R>(f: impl FnOnce(&mut Controller) -> R) -> Option<R> {
    CONTROLLER.with(|c| c.borrow_mut().as_mut().map(f))
}

// ---------- entry points (UI thread) ----------

pub fn install(ctx: Ctx, ui: &AppWindow) {
    CONTROLLER.with(|c| *c.borrow_mut() = Some(Controller::new(ctx.clone(), ui)));
    sync_settings(&ctx, ui);
    crate::pages::install(ctx.clone(), ui);
    crate::self_update::install(ctx.clone(), ui);
    crate::thermal::on_reading(&ctx, ui);
    crate::remote::refresh(&ctx, ui);

    ui.on_navigate({
        let ui = ui.as_weak();
        move |view| {
            let Some(ui) = ui.upgrade() else { return };
            ui.set_view(view.clone());
            with(|c| c.refresh(&ui));
            crate::pages::open(&ui, &view);
            // The assistant follows the page, as the web panel does.
            crate::assistant::view(&view);
        }
    });
    ui.on_open_activity({
        let ui = ui.as_weak();
        move || {
            if let Some(ui) = ui.upgrade() {
                ui.invoke_navigate("activity".into());
            }
        }
    });
    ui.on_open_web(|| {
        crate::platform::open_web_version();
    });
    ui.on_open_assistant({
        let ui = ui.as_weak();
        move |settings| {
            if let Some(ui) = ui.upgrade() {
                crate::assistant::open(&ui, settings);
            }
        }
    });
    ui.on_ask_ai({
        let ui = ui.as_weak();
        move |view, app, question| {
            if let Some(ui) = ui.upgrade() {
                crate::assistant::ask(&ui, &view, &app, &question);
            }
        }
    });
    ui.on_ask_insight({
        let ui = ui.as_weak();
        move |title, detail| {
            if let Some(ui) = ui.upgrade() {
                crate::assistant::ask_insight(&ui, &title, &detail);
            }
        }
    });
    let refresh = |ui: &slint::Weak<AppWindow>| {
        if let Some(ui) = ui.upgrade() {
            with(|c| c.refresh(&ui));
        }
    };
    ui.on_apps_query_changed({
        let ui = ui.as_weak();
        move |_| refresh(&ui)
    });
    ui.on_apps_sort_changed({
        let ui = ui.as_weak();
        move |_| refresh(&ui)
    });
    ui.on_apps_filter_changed({
        let ui = ui.as_weak();
        move |_| refresh(&ui)
    });
    ui.on_apps_toggle_pause({
        let ui = ui.as_weak();
        move || {
            if let Some(u) = ui.upgrade() {
                u.set_apps_paused(!u.get_apps_paused());
            }
            refresh(&ui)
        }
    });
    ui.on_expand({
        let ui = ui.as_weak();
        move |key| {
            if let Some(u) = ui.upgrade() {
                u.set_expanded(key);
                u.set_end_result(ss(""));
            }
            refresh(&ui)
        }
    });
    ui.on_proc_sort_changed({
        let ui = ui.as_weak();
        move |col| {
            with(|c| {
                let p = &mut c.prefs;
                let textual = col == 0;
                if p.proc_sort != col {
                    p.proc_sort = col;
                    p.proc_desc = !textual;
                } else if p.proc_desc == !textual {
                    p.proc_desc = textual;
                } else {
                    p.proc_sort = -1;
                }
                p.save(&crate::platform::data_dir());
                if let Some(u) = ui.upgrade() {
                    u.set_proc_sort(p.proc_sort);
                    u.set_proc_desc(p.proc_desc);
                }
            });
            refresh(&ui)
        }
    });
    ui.on_widths_changed({
        let ui = ui.as_weak();
        move || {
            let Some(u) = ui.upgrade() else { return };
            with(|c| {
                c.prefs.widths = [
                    u.get_w_name(),
                    u.get_w_pid(),
                    u.get_w_cpu(),
                    u.get_w_mem(),
                    u.get_w_net(),
                ];
                c.prefs.save(&crate::platform::data_dir());
            });
        }
    });
    ui.on_show_more_procs({
        let ui = ui.as_weak();
        move || {
            with(|c| c.show_all_procs = true);
            refresh(&ui)
        }
    });
    ui.on_search_online(|| {
        with(|c| c.load_identity(c.identity_for.clone(), true));
    });
    ui.on_end_processes({
        let ui = ui.as_weak();
        let ctx = ctx.clone();
        move |which, tree| {
            let pids: Vec<u32> = if which == "app" {
                with(|c| {
                    c.report.as_ref().and_then(|r| {
                        r.snapshot.apps.iter().find(|a| a.key == c.identity_for).map(|a| {
                            a.processes.iter().filter(|p| p.depth == 0).map(|p| p.pid).collect()
                        })
                    })
                })
                .flatten()
                .unwrap_or_default()
            } else {
                which.parse().ok().into_iter().collect()
            };
            let (ui, ctx) = (ui.clone(), ctx.clone());
            vigil_app::rt::runtime().spawn(async move {
                let text = match storage::end_processes(pids, tree, ctx).await {
                    Ok(r) => {
                        let mut parts = Vec::new();
                        if !r.ended.is_empty() {
                            parts.push(tr!(format!("Ended {} process(es).", r.ended.len()), format!("{} processus arrêté{}.", r.ended.len(), plural(r.ended.len() as u32))));
                        }
                        if !r.failed.is_empty() {
                            parts.push(tr!(
                                format!("{} could not be ended (start Vigil as administrator to end them).", r.failed.len()),
                                format!("{} n'ont pas pu être arrêtés (lancez Vigil en administrateur pour les arrêter).", r.failed.len())
                            ));
                        }
                        if !r.refused.is_empty() {
                            parts.push(tr!(format!("{} protected Windows process(es) left alone.", r.refused.len()), format!("{} processus protégé{} de Windows laissé{} tranquille{}.", r.refused.len(), plural(r.refused.len() as u32), plural(r.refused.len() as u32), plural(r.refused.len() as u32))));
                        }
                        parts.join(" ")
                    }
                    Err(e) => e,
                };
                let _ = ui.upgrade_in_event_loop(move |u| u.set_end_result(ss(text)));
            });
        }
    });
    ui.on_chart_tip(|which, i| {
        with(|c| {
            let Some(d) = c.charts.get(which as usize) else {
                return SharedString::default();
            };
            let i = i.max(0) as usize;
            let (Some(t), Some(last)) = (d.times.get(i), d.times.last()) else {
                return SharedString::default();
            };
            let mut rows: Vec<(f64, String)> = d
                .series
                .iter()
                .filter_map(|(label, v)| {
                    v.get(i)
                        .copied()
                        .flatten()
                        .map(|v| (v, format!("{label}   {}", d.format(v))))
                })
                .collect();
            rows.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut text = if d.clock {
                crate::fmt::capitalize(&crate::fmt::when(*t))
            } else {
                ago(last.saturating_sub(*t))
            };
            for (_, r) in rows {
                text.push('\n');
                text.push_str(&r);
            }
            ss(text)
        })
        .unwrap_or_default()
    });
    ui.on_chart_dot(|which, k, i| {
        with(|c| {
            let d = c.charts.get(which as usize)?;
            let v = d
                .series
                .get(k as usize)?
                .1
                .get(i.max(0) as usize)
                .copied()
                .flatten()?;
            Some(chart::y(v, d.top))
        })
        .flatten()
        .unwrap_or(-1.0)
    });
    ui.on_free_now({
        let ui = ui.as_weak();
        let ctx = ctx.clone();
        move |purge| {
            if let Some(u) = ui.upgrade() {
                u.set_opt_running(true);
            }
            let (ui, ctx) = (ui.clone(), ctx.clone());
            vigil_app::rt::runtime().spawn(async move {
                let run = optimizer::optimizer_run(purge, ctx).await;
                let _ = ui.upgrade_in_event_loop(move |u| {
                    with(|c| {
                        if let Ok(run) = run {
                            c.last_run = Some(run);
                        }
                        c.refresh(&u);
                    });
                });
            });
        }
    });
    ui.on_live_changed({
        let ctx = ctx.clone();
        move |enabled, index| {
            let settings = LiveSettings {
                enabled,
                threshold: (70 + 5 * index.clamp(0, 5)) as u8,
            };
            optimizer::optimizer_set_settings(settings, ctx.clone(), ctx.state::<OptimizerState>());
        }
    });
    ui.on_lever({
        let ctx = ctx.clone();
        move |key| {
            let view = optimizer::optimizer_state(ctx.clone(), ctx.state::<OptimizerState>());
            let Some(l) = view.levers.into_iter().find(|l| l.key == key.as_str()) else {
                return;
            };
            let ctx = ctx.clone();
            vigil_app::rt::runtime().spawn(async move {
                let _ = match l.kind {
                    LeverKind::VirtualMachine => {
                        optimizer::optimizer_wsl_shutdown(ctx).await.map(|_| ())
                    }
                    _ => storage::end_processes(l.pids, true, ctx).await.map(|_| ()),
                };
            });
        }
    });
    ui.on_language_changed({
        let ctx = ctx.clone();
        move |i| {
            let pref = match i {
                1 => Preference::En,
                2 => Preference::Fr,
                _ => Preference::System,
            };
            language::language_set(pref, ctx.clone());
        }
    });
    ui.on_autostart_changed(|on| {
        if let Err(e) = crate::platform::set_autostart(on) {
            eprintln!("autostart: {e}");
        }
    });
    ui.on_interval_changed({
        let ctx = ctx.clone();
        move |i| {
            vigil_app::set_refresh_interval(&ctx, INTERVALS[i.clamp(0, 3) as usize]);
        }
    });
}

/// Settings dialog values, and the bundled translation for the current language.
fn sync_settings(ctx: &Ctx, ui: &AppWindow) {
    let lang = language::language_get(ctx.clone());
    let _ = slint::select_bundled_translation(match lang.resolved {
        Lang::Fr => "fr",
        Lang::En => "en",
    });
    let system = match Preference::System.resolve() {
        Lang::Fr => "Français",
        Lang::En => "English",
    };
    ui.set_languages(ModelRc::new(VecModel::from(vec![
        ss(tr!(
            format!("Same as the system ({system})"),
            format!("Comme le système ({system})")
        )),
        ss("English"),
        ss("Français"),
    ])));
    ui.set_language_index(match lang.preference {
        Preference::System => 0,
        Preference::En => 1,
        Preference::Fr => 2,
    });
    ui.set_autostart(crate::platform::autostart_enabled());
    // Memory Live mode: shown in Settings and on the Memory page.
    let live = ctx.state::<OptimizerState>().settings();
    ui.set_live_enabled(live.enabled);
    ui.set_live_threshold_index(((live.threshold.clamp(70, 95) - 70) / 5) as i32);
    let thresholds: Vec<SharedString> = (0..6)
        .map(|i| {
            let p = pct((70 + 5 * i) as f64, 0);
            ss(tr!(
                format!("{p} of RAM"),
                format!("{p} de la mémoire vive")
            ))
        })
        .collect();
    ui.set_live_thresholds(ModelRc::new(VecModel::from(thresholds)));
    let intervals: Vec<SharedString> = INTERVALS
        .iter()
        .map(|ms| {
            let decimals = if ms % 1000 == 0 { 0 } else { 1 };
            ss(format!(
                "{}\u{202f}s",
                crate::fmt::num(*ms as f64 / 1000.0, decimals)
            ))
        })
        .collect();
    ui.set_intervals(ModelRc::new(VecModel::from(intervals)));
    let interval = vigil_app::refresh_interval(ctx);
    ui.set_interval_index(INTERVALS.iter().position(|v| *v == interval).unwrap_or(1) as i32);
    ui.set_system_name(ss(if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    }));
}

pub fn on_report(ui: &AppWindow, report: Arc<Report>) {
    crate::assistant::on_report(&report);
    with(|c| c.on_report(ui, report));
}

pub fn on_event(ui: &AppWindow, name: &str) {
    match name {
        "language-changed" => {
            if let Some(ctx) = with(|c| c.ctx.clone()) {
                sync_settings(&ctx, ui);
            }
            crate::relabel_tray();
            with(|c| c.refresh(ui));
            with(|c| crate::thermal::on_reading(&c.ctx, ui));
            with(|c| crate::remote::refresh(&c.ctx, ui));
            with(|c| crate::self_update::refresh(&c.ctx, ui));
            crate::pages::relabel(ui);
        }
        "weekly" => crate::pages::on_weekly(ui),
        "self-update" => {
            with(|c| crate::self_update::refresh(&c.ctx, ui));
        }
        "software-scan" => crate::updates::on_scan(),
        "disk-scan-progress" => crate::storage::on_progress(),
        "disk-scan-done" => crate::storage::on_done(),
        "health" => crate::sysinfo::on_health(),
        "crashes" => crate::crashes::on_crashes(),
        "thermal" => {
            with(|c| crate::thermal::on_reading(&c.ctx, ui));
        }
        "remote" => {
            with(|c| crate::remote::refresh(&c.ctx, ui));
        }
        "identity-flags" => {
            with(|c| {
                c.flags = identity::identity_flags(c.ctx.state::<identity::IdentityState>())
                    .into_iter()
                    .map(|f| (f.key, f.reason))
                    .collect();
                c.refresh(ui);
            });
        }
        "activity" => {
            with(|c| ui.set_unread(crate::pages::unread(&c.ctx) as i32));
            crate::pages::on_activity(ui);
        }
        "optimizer" => {
            with(|c| {
                let live = c.ctx.state::<OptimizerState>().settings();
                ui.set_live_enabled(live.enabled);
                ui.set_live_threshold_index(((live.threshold.clamp(70, 95) - 70) / 5) as i32);
                if ui.get_view() == "memory" {
                    c.optimizer(ui);
                }
            });
        }
        _ => {}
    }
    let _ = i18n::current();
}

/// Warnings and worse first, then the rest, in the engine's order.
fn sorted_insights(r: &Report) -> impl Iterator<Item = &vigil_core::model::Insight> {
    r.insights
        .iter()
        .filter(|i| i.severity != Severity::Info)
        .chain(r.insights.iter().filter(|i| i.severity == Severity::Info))
}

fn insight_row(i: &vigil_core::model::Insight) -> InsightRow {
    InsightRow {
        title: ss(&i.title),
        detail: ss(&i.detail),
        suggestion: ss(i.suggestion.clone().unwrap_or_default()),
        severity: match i.severity {
            Severity::Info => 0,
            Severity::Warning => 1,
            Severity::Critical => 2,
        },
        label: ss(match i.severity {
            Severity::Info => tr!("GOOD TO KNOW", "BON À SAVOIR"),
            Severity::Warning => tr!("WORTH A LOOK", "À REGARDER"),
            Severity::Critical => tr!("IMPORTANT", "IMPORTANT"),
        }),
    }
}
