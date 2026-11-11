//! The System info page: the health check (vigil-core's verdicts, re-checked
//! every few hours by vigil-app) and the hardware and software inventory.
//! Both are read off the UI thread and cached by vigil-app.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use vigil_app::health::{self as app_health, HealthState};
use vigil_app::storage::{self as app_storage, InventoryState};
use vigil_app::Ctx;
use vigil_core::health::{Area, Check, HealthReport, Status};
use vigil_core::inventory::{Group, Inventory, Tone};
use vigil_core::tr;

use crate::fmt::{num, relative};
use crate::mock;
use crate::mock_admin;
use crate::{
    Anticipate, AppWindow, FieldPair, GroupView, HCard, HCardRow, NavRow, SystemPage, TableRow,
};

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Page) -> R) -> Option<R> {
    PAGE.with(|p| p.borrow_mut().as_mut().map(f))
}

fn ss(s: impl Into<SharedString>) -> SharedString {
    s.into()
}

fn list<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

struct Page {
    ctx: Ctx,
    ui: slint::Weak<AppWindow>,
    inventory: Option<Arc<Inventory>>,
    inv_loading: bool,
    inv_error: String,
    health: Option<HealthReport>,
    health_busy: bool,
    health_error: String,
    current: String,
    /// A table's sort: (column, descending), by group id.
    sorts: HashMap<String, (usize, bool)>,
    copied: slint::Timer,
    /// The language the cached data was worded in.
    lang_fr: bool,
}

fn status_index(s: Status) -> i32 {
    match s {
        Status::Good => 0,
        Status::Watch => 1,
        Status::Problem => 2,
    }
}

fn status_label(s: Status) -> &'static str {
    match s {
        Status::Good => tr!("In order", "En ordre"),
        Status::Watch => tr!("To watch", "À surveiller"),
        Status::Problem => tr!("Problem", "Problème"),
    }
}

fn area_key(a: Area) -> &'static str {
    match a {
        Area::Disk => "disk",
        Area::Space => "space",
        Area::Battery => "battery",
        Area::Memory => "memory",
        Area::Stability => "stability",
        Area::Windows => "windows",
        Area::Restart => "restart",
        Area::Updates => "updates",
        Area::Security => "security",
        Area::Temperature => "temperature",
    }
}

fn tone_index(t: Tone) -> i32 {
    match t {
        Tone::Good => 0,
        Tone::Neutral => 1,
        Tone::Warning => 2,
        Tone::Bad => 3,
    }
}

fn card(c: &Check) -> HCard {
    HCard {
        blank: false,
        area: ss(area_key(c.area)),
        status: status_index(c.status),
        status_label: ss(status_label(c.status)),
        title: ss(&c.title),
        figure: ss(c.figure.clone().unwrap_or_default()),
        gauge: c.gauge.map_or(-1.0, |g| (g / 100.0).clamp(0.0, 1.0) as f32),
        summary: ss(&c.summary),
        advice: ss(c.advice.clone().unwrap_or_default()),
        anticipate: c.anticipate,
        group: ss(c.group.clone().unwrap_or_default()),
    }
}

/// Cards in rows of `n`, the last row padded with blank cells so every
/// column keeps the same width.
fn rows_of(cards: &[HCard], n: usize) -> Vec<HCardRow> {
    cards
        .chunks(n)
        .map(|chunk| {
            let mut items = chunk.to_vec();
            while items.len() < n {
                items.push(HCard {
                    blank: true,
                    ..Default::default()
                });
            }
            HCardRow { items: list(items) }
        })
        .collect()
}

/// Sizes ("1.2 GB", "1,2 Go") and numbers sort by value, text alphabetically.
fn sort_key(s: &str) -> Option<f64> {
    let t = s.trim();
    let units = [
        ("TB", 4),
        ("To", 4),
        ("GB", 3),
        ("Go", 3),
        ("MB", 2),
        ("Mo", 2),
        ("KB", 1),
        ("Ko", 1),
        ("B", 0),
        ("o", 0),
    ];
    let (digits, power) = units
        .iter()
        .find_map(|(u, p)| t.strip_suffix(u).map(|d| (d.trim(), *p)))
        .unwrap_or((t, 0));
    let clean: String = digits
        .chars()
        .filter(|c| !matches!(c, ' ' | '\u{a0}' | '\u{202f}'))
        .collect();
    let clean = if vigil_core::i18n::is_fr() {
        clean.replace(',', ".")
    } else {
        clean.replace(',', "")
    };
    clean.parse::<f64>().ok().map(|n| n * 1024f64.powi(power))
}

impl Page {
    fn page<'a>(&self, ui: &'a AppWindow) -> SystemPage<'a> {
        ui.global::<SystemPage>()
    }

    fn redraw(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            self.render(&ui);
        }
    }

    fn open(&mut self) {
        let fr = vigil_core::i18n::is_fr();
        if self.lang_fr != fr {
            // The texts come in the language they were collected in.
            self.inventory = None;
            self.health = None;
            self.lang_fr = fr;
        }
        if self.inventory.is_none() && !self.inv_loading {
            self.load_inventory(false);
        }
        if self.health.is_none() && !self.health_busy {
            self.load_health(false);
        }
        self.redraw();
    }

    fn load_inventory(&mut self, refresh: bool) {
        self.inv_loading = true;
        self.inv_error.clear();
        self.redraw();
        if mock::enabled() {
            slint::Timer::single_shot(Duration::from_millis(700), || {
                with(|p| {
                    p.inv_loading = false;
                    p.inventory = Some(Arc::new(mock_admin::inventory()));
                    p.publish();
                    p.redraw();
                });
            });
            return;
        }
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let result =
                app_storage::system_inventory(refresh, ctx.state::<InventoryState>()).await;
            let _ = ui.upgrade_in_event_loop(move |_| {
                with(|p| {
                    p.inv_loading = false;
                    match result {
                        Ok(inv) => p.inventory = Some(inv),
                        Err(e) => p.inv_error = e,
                    }
                    p.publish();
                    p.redraw();
                });
            });
        });
    }

    fn load_health(&mut self, refresh: bool) {
        self.health_busy = true;
        self.health_error.clear();
        self.redraw();
        if mock::enabled() {
            let delay = if refresh { 1200 } else { 500 };
            slint::Timer::single_shot(Duration::from_millis(delay), move || {
                with(|p| {
                    p.health_busy = false;
                    let mut report = mock_admin::health();
                    if refresh {
                        report.checked_at_ms = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or_default();
                    }
                    p.health = Some(report);
                    p.publish();
                    p.redraw();
                });
            });
            return;
        }
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let state = ctx.state::<HealthState>();
            let result = app_health::health_check(refresh, ctx.clone(), state).await;
            let _ = ui.upgrade_in_event_loop(move |_| {
                with(|p| {
                    p.health_busy = false;
                    match result {
                        Ok(r) => p.health = Some(r),
                        Err(e) => p.health_error = e,
                    }
                    p.publish();
                    p.redraw();
                });
            });
        });
    }

    fn render(&mut self, ui: &AppWindow) {
        let page = self.page(ui);
        let intro = tr!(
            "What this computer is made of and what runs on it, with a word of explanation where useful.",
            "Ce que contient cet ordinateur et ce qui tourne dessus, avec un mot d'explication quand c'est utile."
        );
        page.set_subtitle(ss(match &self.inventory {
            Some(inv) => {
                let secs = num(inv.collected_ms as f64 / 1000.0, 1);
                tr!(
                    format!("{intro} Collected in {secs} s."),
                    format!("{intro} Collecté en {secs}\u{a0}s.")
                )
            }
            None => intro.to_owned(),
        }));
        page.set_loading(self.inv_loading);
        page.set_has_inventory(self.inventory.is_some());
        page.set_error(ss(&self.inv_error));
        self.render_health(ui);
        self.render_inventory(ui);
    }

    fn render_health(&self, ui: &AppWindow) {
        let page = self.page(ui);
        page.set_h_busy(self.health_busy);
        let Some(r) = &self.health else {
            page.set_h_state(if self.health_error.is_empty() { 0 } else { 1 });
            page.set_h_error(ss(&self.health_error));
            return;
        };
        page.set_h_state(2);
        page.set_h_verdict(status_index(r.verdict));
        page.set_h_headline(ss(&r.headline));
        let attention: Vec<&Check> = r
            .checks
            .iter()
            .filter(|c| c.status != Status::Good)
            .collect();
        let good: Vec<&Check> = r
            .checks
            .iter()
            .filter(|c| c.status == Status::Good)
            .collect();
        let problems = attention
            .iter()
            .filter(|c| c.status == Status::Problem)
            .count();
        let watch = attention.len() - problems;
        let mut parts = Vec::new();
        if problems > 0 {
            parts.push(tr!(
                format!("{problems} problem{}", if problems > 1 { "s" } else { "" }),
                format!("{problems} problème{}", if problems > 1 { "s" } else { "" })
            ));
        }
        if watch > 0 {
            parts.push(tr!(
                format!("{watch} to watch"),
                format!("{watch} à surveiller")
            ));
        }
        if !good.is_empty() {
            parts.push(tr!(
                format!("{} in order", good.len()),
                format!("{} en ordre", good.len())
            ));
        }
        let when = relative(r.checked_at_ms);
        parts.push(tr!(format!("Checked {when}"), format!("Vérifié {when}")));
        page.set_h_counts(ss(parts.join(" · ")));
        page.set_h_anticipate(list(
            attention
                .iter()
                .filter(|c| c.anticipate)
                .map(|c| Anticipate {
                    status: status_index(c.status),
                    title: ss(&c.title),
                    summary: ss(&c.summary),
                    group: ss(c.group.clone().unwrap_or_default()),
                })
                .collect(),
        ));
        let cards: Vec<HCard> = attention.iter().map(|c| card(c)).collect();
        page.set_h_rows4(list(rows_of(&cards, 4)));
        page.set_h_rows2(list(rows_of(&cards, 2)));
        let tiles: Vec<HCard> = good.iter().map(|c| card(c)).collect();
        page.set_h_tiles5(list(rows_of(&tiles, 5)));
        page.set_h_tiles3(list(rows_of(&tiles, 3)));
        page.set_h_has_good(!tiles.is_empty());
        page.set_h_admin(ss(if r.needs_admin.is_empty() {
            String::new()
        } else {
            let l = r.needs_admin.join(", ");
            tr!(
                format!("Run Vigil as administrator to also check: {l}."),
                format!("Lancez Vigil en administrateur pour vérifier aussi\u{202f}: {l}.")
            )
        }));
    }

    fn render_inventory(&mut self, ui: &AppWindow) {
        let page = self.page(ui);
        let Some(inv) = self.inventory.clone() else {
            return;
        };
        let mut nav = Vec::new();
        for s in &inv.sections {
            nav.push(NavRow {
                kind: 0,
                id: ss(&s.id),
                title: ss(s.title.to_uppercase()),
                tone: 1,
            });
            for g in &s.groups {
                nav.push(NavRow {
                    kind: 1,
                    id: ss(&g.id),
                    title: ss(&g.title),
                    tone: tone_index(g.tone),
                });
            }
        }
        page.set_nav(list(nav));
        let groups: Vec<&Group> = inv.sections.iter().flat_map(|s| &s.groups).collect();
        if !groups.iter().any(|g| g.id == self.current) {
            self.current = groups.first().map(|g| g.id.clone()).unwrap_or_default();
        }
        page.set_current(ss(&self.current));
        let q = page.get_query().trim().to_lowercase();
        let shown: Vec<GroupView> = if q.is_empty() {
            groups
                .iter()
                .find(|g| g.id == self.current)
                .map(|g| vec![self.group_view(g, None)])
                .unwrap_or_default()
        } else {
            groups.iter().filter_map(|g| self.matching(g, &q)).collect()
        };
        page.set_no_match(ss(if !q.is_empty() && shown.is_empty() {
            let raw = page.get_query();
            tr!(
                format!("Nothing matches “{raw}”."),
                format!("Aucun résultat pour «\u{a0}{raw}\u{a0}».")
            )
        } else {
            String::new()
        }));
        page.set_groups(list(shown));
        page.set_report_public(ss(self.report(&inv, false)));
        page.set_report_all(ss(self.report(&inv, true)));
    }

    /// Only what matches the search; `None` when nothing does.
    fn matching(&self, g: &Group, q: &str) -> Option<GroupView> {
        if g.title.to_lowercase().contains(q) {
            return Some(self.group_view(g, None));
        }
        let fields: Vec<usize> = g
            .fields
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                format!("{} {}", f.label, f.value)
                    .to_lowercase()
                    .contains(q)
            })
            .map(|(i, _)| i)
            .collect();
        let rows: Vec<usize> = g
            .table
            .as_ref()
            .map(|t| {
                t.rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.join(" ").to_lowercase().contains(q))
                    .map(|(i, _)| i)
                    .collect()
            })
            .unwrap_or_default();
        if fields.is_empty() && rows.is_empty() {
            return None;
        }
        Some(self.group_view(g, Some((fields, rows))))
    }

    fn group_view(&self, g: &Group, only: Option<(Vec<usize>, Vec<usize>)>) -> GroupView {
        let fields: Vec<&vigil_core::inventory::Field> = match &only {
            Some((keep, _)) => keep.iter().filter_map(|i| g.fields.get(*i)).collect(),
            None => g.fields.iter().collect(),
        };
        let pairs: Vec<FieldPair> = fields
            .chunks(2)
            .map(|p| FieldPair {
                a_label: ss(&p[0].label),
                a_value: ss(&p[0].value),
                a_private: p[0].private,
                has_b: p.len() > 1,
                b_label: ss(p.get(1).map_or("", |f| f.label.as_str())),
                b_value: ss(p.get(1).map_or("", |f| f.value.as_str())),
                b_private: p.get(1).is_some_and(|f| f.private),
            })
            .collect();
        let (mut columns, mut weights, mut rows, mut count) =
            (Vec::new(), Vec::new(), Vec::new(), String::new());
        let (sort_col, sort_desc) = self
            .sorts
            .get(&g.id)
            .map_or((-1, false), |(c, d)| (*c as i32, *d));
        if let Some(t) = &g.table {
            let mut data: Vec<&Vec<String>> = match &only {
                Some((_, keep)) if !keep.is_empty() => {
                    keep.iter().filter_map(|i| t.rows.get(*i)).collect()
                }
                Some(_) => Vec::new(),
                None => t.rows.iter().collect(),
            };
            if let Some((col, desc)) = self.sorts.get(&g.id) {
                data.sort_by(|a, b| {
                    let (x, y) = (
                        a.get(*col).map_or("", String::as_str),
                        b.get(*col).map_or("", String::as_str),
                    );
                    let ord = match (sort_key(x), sort_key(y)) {
                        (Some(nx), Some(ny)) => {
                            nx.partial_cmp(&ny).unwrap_or(std::cmp::Ordering::Equal)
                        }
                        _ => x.to_lowercase().cmp(&y.to_lowercase()),
                    };
                    if *desc {
                        ord.reverse()
                    } else {
                        ord
                    }
                });
            }
            if !data.is_empty() || only.is_none() {
                columns = t.columns.iter().map(ss).collect();
                // Each column as wide as its longest text needs, within bounds.
                weights = (0..t.columns.len())
                    .map(|c| {
                        let longest = data
                            .iter()
                            .map(|r| r.get(c).map_or(0, |s| s.chars().count()))
                            .chain(std::iter::once(t.columns[c].chars().count()))
                            .max()
                            .unwrap_or(4);
                        longest.clamp(6, 48) as f32
                    })
                    .collect();
                let n = data.len();
                count = tr!(
                    format!("{n} row{}", if n == 1 { "" } else { "s" }),
                    format!("{n} ligne{}", if n > 1 { "s" } else { "" })
                );
                rows = data
                    .into_iter()
                    .map(|r| TableRow {
                        cells: list(r.iter().map(ss).collect()),
                    })
                    .collect();
            }
        }
        GroupView {
            id: ss(&g.id),
            title: ss(&g.title),
            summary: ss(g.summary.clone().unwrap_or_default()),
            tone: tone_index(g.tone),
            pairs: list(pairs),
            columns: list(columns),
            weights: list(weights),
            rows: list(rows),
            sort_col,
            sort_desc,
            count: ss(count),
        }
    }

    /// The plain-text report for a support ticket; private fields optional.
    fn report(&self, inv: &Inventory, private: bool) -> String {
        let mut out = Vec::new();
        for s in &inv.sections {
            out.push(format!("=== {} ===", s.title.to_uppercase()));
            for g in &s.groups {
                out.push(String::new());
                out.push(format!("## {}", g.title));
                if let Some(sm) = &g.summary {
                    out.push(sm.clone());
                }
                for f in &g.fields {
                    if private || !f.private {
                        out.push(format!("{}: {}", f.label, f.value));
                    }
                }
                if let Some(t) = &g.table {
                    out.push(t.columns.join(" | "));
                    for r in &t.rows {
                        out.push(r.join(" | "));
                    }
                }
            }
            out.push(String::new());
        }
        out.join("\n")
    }
}

pub fn install(ctx: Ctx, ui: &AppWindow) {
    PAGE.with(|p| {
        *p.borrow_mut() = Some(Page {
            ctx,
            ui: ui.as_weak(),
            inventory: None,
            inv_loading: false,
            inv_error: String::new(),
            health: None,
            health_busy: false,
            health_error: String::new(),
            current: "overview".into(),
            sorts: HashMap::new(),
            copied: slint::Timer::default(),
            lang_fr: vigil_core::i18n::is_fr(),
        })
    });
    let page = ui.global::<SystemPage>();
    page.on_refresh(|| {
        with(|p| p.load_inventory(true));
    });
    page.on_recheck(|| {
        with(|p| p.load_health(true));
    });
    page.on_select(|id| {
        with(|p| {
            p.current = id.to_string();
            p.redraw();
        });
    });
    page.on_query_changed(|_| {
        with(|p| p.redraw());
    });
    page.on_sort(|id, col| {
        with(|p| {
            let id = id.to_string();
            let col = col.max(0) as usize;
            let next = match p.sorts.get(&id) {
                Some((c, desc)) if *c == col => (col, !desc),
                _ => (col, false),
            };
            p.sorts.insert(id, next);
            p.redraw();
        });
    });
    page.on_copy_done({
        let weak = ui.as_weak();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.global::<SystemPage>().set_copied(true);
            let weak = weak.clone();
            with(|p| {
                p.copied.start(
                    slint::TimerMode::SingleShot,
                    Duration::from_millis(1800),
                    move || {
                        if let Some(ui) = weak.upgrade() {
                            ui.global::<SystemPage>().set_copied(false);
                        }
                    },
                )
            });
        }
    });
}

pub fn open() {
    with(|p| p.open());
}

/// The background check found new results.
pub fn on_health() {
    with(|p| {
        if let Some(r) = app_health::current(&p.ctx) {
            if !mock::enabled() {
                p.health = Some(r);
                p.publish();
                p.redraw();
            }
        }
    });
}

pub fn relabel(ui: &AppWindow) {
    with(|p| {
        if ui.get_view() == "system" {
            p.open();
        } else {
            p.inventory = None;
            p.health = None;
            p.lang_fr = vigil_core::i18n::is_fr();
        }
    });
}

impl Page {
    /// The health check and the inventory for the AI assistant's context. The
    /// assistant's page leaves private fields out, as the web version does.
    fn publish(&self) {
        if self.inventory.is_none() && self.health.is_none() {
            return;
        }
        crate::assistant::context(
            "system",
            || serde_json::json!({ "inventory": self.inventory.as_deref(), "health": self.health }),
        );
    }
}

/// The System info page's data for the AI assistant's context.
pub fn publish_context() {
    with(|p| p.publish());
}
