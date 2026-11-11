//! The Updates page (the former Ressac): installed apps with an update, a rule
//! per app, updates one by one or all at once, and the installers of apps that
//! can't update silently. The package managers run in vigil-app; this module
//! shows what they say and runs their commands off the UI thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use vigil_app::software::{self as app_software, InstallerFile, SoftwareState, SoftwareView};
use vigil_app::{Channel, Ctx};
use vigil_core::software::policy::{self, Policy};
use vigil_core::software::{DetailField, ScannedApp};
use vigil_core::tr;

use crate::fmt::{ago, bytes};
use crate::mock;
use crate::mock_admin;
use crate::{AppWindow, InstallerRow, SourceRow, SwField, SwRow, UpdatesPage};
use vigil_app::software::BackgroundCheck;

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Page) -> R) -> Option<R> {
    PAGE.with(|p| p.borrow_mut().as_mut().map(f))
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

const DAY_MS: u64 = 86_400_000;

#[derive(Clone)]
enum Phase {
    Running(String),
    Done {
        ok: bool,
        wizard: bool,
        line: String,
    },
}

struct AllProgress {
    done: usize,
    total: usize,
    current: String,
    /// The apps left to update, in order.
    queue: Vec<String>,
}

/// Which version an update goes to.
#[derive(Clone)]
enum Target {
    Latest,
    Version(String),
    /// The newest build of this major version (asked to the package manager
    /// on the worker thread, never on the UI thread).
    WithinMajor(String),
}

struct Page {
    ctx: Ctx,
    ui: slint::Weak<AppWindow>,
    view: Option<SoftwareView>,
    scanning: bool,
    rows: Rc<VecModel<SwRow>>,
    phases: HashMap<String, Phase>,
    all: Option<AllProgress>,
    icons: HashMap<String, slint::Image>,
    icons_asked: bool,
    installers: Vec<InstallerFile>,
    error: String,
    // The selected app's details, asked when it is selected.
    fields: Option<Vec<DetailField>>,
    detail_req: u64,
    versions: Option<Vec<String>>,
    task: String,
    /// The package managers in Settings › Updates, in order.
    sources: Vec<&'static str>,
}

fn manager_label(m: &str) -> &str {
    match m {
        "winget" => "winget",
        "choco" => "Chocolatey",
        "*" => "",
        other => other,
    }
}

/// Initials on a colour derived from the name, like the web version (and Ressac).
fn initials(name: &str) -> (String, slint::Color) {
    let mut h: u32 = 0;
    for c in name.encode_utf16() {
        h = (h * 31 + u32::from(c)) % 360;
    }
    let clean: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ')
        .collect();
    let letters: String = clean
        .split_whitespace()
        .take(2)
        .filter_map(|w| w.chars().next())
        .collect::<String>()
        .to_uppercase();
    (
        if letters.is_empty() {
            "?".into()
        } else {
            letters
        },
        hsl(h as f32, 0.55, 0.45),
    )
}

fn hsl(h: f32, s: f32, l: f32) -> slint::Color {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let u = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    slint::Color::from_rgb_u8(u(r), u(g), u(b))
}

/// "data:image/png;base64,…" → pixels, decoded off the UI thread.
fn decode_icon(url: &str) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    let data = url.split_once(',')?.1;
    let bytes = base64_decode(data)?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    Some(slint::SharedPixelBuffer::clone_from_slice(
        img.as_raw(),
        img.width(),
        img.height(),
    ))
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let clean: Vec<u8> = s
        .bytes()
        .filter(|c| !c.is_ascii_whitespace() && *c != b'=')
        .collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= val(c)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

fn policy_of<'a>(view: &'a SoftwareView, a: &ScannedApp) -> Option<&'a Policy> {
    view.settings.policies.get(&a.package.key())
}

impl Page {
    fn page<'a>(&self, ui: &'a AppWindow) -> UpdatesPage<'a> {
        ui.global::<UpdatesPage>()
    }

    fn apps(&self) -> &[ScannedApp] {
        self.view
            .as_ref()
            .and_then(|v| v.scan.as_ref())
            .map_or(&[], |s| s.apps.as_slice())
    }

    fn find(&self, key: &str) -> Option<&ScannedApp> {
        self.apps().iter().find(|a| a.package.key() == key)
    }

    fn offered(&self) -> Vec<&ScannedApp> {
        let Some(view) = self.view.as_ref() else {
            return Vec::new();
        };
        self.apps()
            .iter()
            .filter(|a| policy::wants_update(a, policy_of(view, a)))
            .collect()
    }

    fn held(&self) -> Vec<&ScannedApp> {
        let Some(view) = self.view.as_ref() else {
            return Vec::new();
        };
        self.apps()
            .iter()
            .filter(|a| policy_of(view, a).is_some_and(|p| *p != Policy::Latest))
            .collect()
    }

    fn icon_of(&self, name: &str) -> Option<slint::Image> {
        self.icons.get(&name.to_lowercase()).cloned()
    }

    // ---------- loading ----------

    fn open(&mut self) {
        if self.view.is_none() {
            self.load_state(true);
        } else if let Some(ui) = self.ui.upgrade() {
            self.render(&ui);
        }
        self.load_installers();
        self.load_icons();
    }

    /// Reads the cached scan and settings; checks now if never checked or
    /// the cache is older than a day (like the web version).
    fn load_state(&mut self, scan_if_old: bool) {
        if mock::enabled() {
            let view = mock_admin::software_view();
            self.got_state(view, scan_if_old);
            return;
        }
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let result = app_software::software_state(ctx).await;
            let _ = ui.upgrade_in_event_loop(move |_| {
                with(|p| match result {
                    Ok(view) => p.got_state(view, scan_if_old),
                    Err(e) => {
                        p.error = e;
                        p.redraw();
                    }
                });
            });
        });
    }

    fn got_state(&mut self, view: SoftwareView, scan_if_old: bool) {
        publish(&view);
        let stale = view
            .scan
            .as_ref()
            .is_none_or(|s| now_ms().saturating_sub(s.refreshed_ms) > DAY_MS);
        self.scanning = view.scanning;
        self.view = Some(view);
        self.redraw();
        if let Some(ui) = self.ui.upgrade() {
            if ui.get_settings_open() {
                self.settings_to_ui(&ui);
            }
        }
        if scan_if_old && stale && !self.scanning {
            self.scan();
        }
    }

    fn scan(&mut self) {
        self.scanning = true;
        self.error.clear();
        self.redraw();
        let ui = self.ui.clone();
        if mock::enabled() {
            slint::Timer::single_shot(Duration::from_millis(1500), move || {
                let scan = mock_admin::software_rescan();
                with(|p| {
                    p.scanning = false;
                    if let Some(v) = p.view.as_mut() {
                        v.scan = Some(scan);
                    }
                    p.redraw();
                });
                drop(ui);
            });
            return;
        }
        let ctx = self.ctx.clone();
        vigil_app::rt::runtime().spawn(async move {
            let result = app_software::software_scan(ctx).await;
            let _ = ui.upgrade_in_event_loop(move |_| {
                with(|p| {
                    p.scanning = false;
                    match result {
                        Ok(scan) => {
                            if let Some(v) = p.view.as_mut() {
                                v.scan = Some(scan);
                            }
                        }
                        Err(e) => p.error = e,
                    }
                    p.redraw();
                });
            });
        });
    }

    fn load_installers(&mut self) {
        self.installers = if mock::enabled() {
            mock_admin::installers()
        } else {
            // A few directory reads in Vigil's own download folder.
            app_software::software_installers(self.ctx.clone())
        };
        self.redraw();
    }

    /// The apps' official icons, extracted once (PowerShell on Windows).
    fn load_icons(&mut self) {
        if self.icons_asked || mock::enabled() {
            return;
        }
        self.icons_asked = true;
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let Ok(list) = app_software::software_icons(ctx).await else {
                return;
            };
            let decoded: Vec<(String, slint::SharedPixelBuffer<slint::Rgba8Pixel>)> = list
                .iter()
                .filter_map(|i| Some((i.name.to_lowercase(), decode_icon(&i.url)?)))
                .collect();
            if decoded.is_empty() {
                return;
            }
            let _ = ui.upgrade_in_event_loop(move |_| {
                with(|p| {
                    for (name, pixels) in decoded {
                        p.icons.insert(name, slint::Image::from_rgba8(pixels));
                    }
                    p.redraw();
                });
            });
        });
    }

    fn redraw(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            self.render(&ui);
        }
    }

    // ---------- what is shown ----------

    fn render(&mut self, ui: &AppWindow) {
        let page = self.page(ui);
        let apps_n = self.apps().len();
        let offered_n = self.offered().len();
        let held_n = self.held().len();
        page.set_scanning(self.scanning);
        page.set_has_scan(self.view.as_ref().is_some_and(|v| v.scan.is_some()));
        page.set_offered(offered_n as i32);
        page.set_error(ss(&self.error));
        let s = |n: usize| {
            if n > 1 || (n == 0 && !vigil_core::i18n::is_fr()) {
                "s"
            } else {
                ""
            }
        };
        page.set_subtitle(ss(match self.view.as_ref().and_then(|v| v.scan.as_ref()) {
            Some(scan) => {
                let when = ago(now_ms().saturating_sub(scan.refreshed_ms));
                tr!(
                    format!("{offered_n} update{} available among {apps_n} app{} · checked {when}", s(offered_n), s(apps_n)),
                    format!(
                        "{offered_n} mise{} à jour disponible{} pour {apps_n} application{} · vérifié {when}",
                        s(offered_n),
                        s(offered_n),
                        s(apps_n)
                    )
                )
            }
            None => tr!("Checking what is installed…", "Recherche des applications installées…").into(),
        }));
        page.set_tabs(ModelRc::new(VecModel::from(vec![
            ss(tr!(
                format!("Updates ({offered_n})"),
                format!("Mises à jour ({offered_n})")
            )),
            ss(tr!(
                format!("All apps ({apps_n})"),
                format!("Toutes les applis ({apps_n})")
            )),
            ss(tr!(
                format!("Pinned & ignored ({held_n})"),
                format!("Épinglées et ignorées ({held_n})")
            )),
            ss(tr!(
                format!("Downloaded ({})", self.installers.len()),
                format!("Téléchargées ({})", self.installers.len())
            )),
        ])));
        page.set_all_label(ss(match &self.all {
            Some(a) => tr!(
                format!("Updating {}/{}…", a.done + 1, a.total),
                format!("Mise à jour {}/{}…", a.done + 1, a.total)
            ),
            None => tr!(
                format!("Update all ({offered_n})"),
                format!("Tout mettre à jour ({offered_n})")
            ),
        }));
        page.set_updating_all(self.all.is_some());
        if let Some(a) = &self.all {
            page.set_all_current(ss(&a.current));
            page.set_all_fill(a.done as f32 / a.total.max(1) as f32);
        }
        page.set_errors(ModelRc::new(VecModel::from(
            self.view
                .as_ref()
                .and_then(|v| v.scan.as_ref())
                .map(|s| {
                    s.errors
                        .iter()
                        .map(|e| {
                            ss(if e.manager == "*" {
                                e.message.clone()
                            } else {
                                format!("{}: {}", manager_label(&e.manager), e.message)
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        )));

        let tab = page.get_tab();
        let q = page.get_query().trim().to_lowercase();
        let base: Vec<&ScannedApp> = match tab {
            0 => self.offered(),
            2 => self.held(),
            _ => self.apps().iter().collect(),
        };
        let rows: Vec<SwRow> = base
            .into_iter()
            .filter(|a| {
                q.is_empty()
                    || format!(
                        "{} {} {}",
                        a.package.name,
                        a.package.id,
                        a.package.publisher.as_deref().unwrap_or("")
                    )
                    .to_lowercase()
                    .contains(&q)
            })
            .map(|a| self.row(a))
            .collect();
        crate::pages::sync(&self.rows, rows);
        page.set_empty_title(ss(if tab == 0 {
            tr!("Everything is up to date", "Tout est à jour")
        } else {
            tr!("Nothing here", "Rien ici")
        }));
        page.set_empty_hint(ss(if tab == 0 {
            tr!(
                "Vigil checks again in the background and tells you when something new arrives.",
                "Vigil vérifie de nouveau en arrière-plan et vous prévient dès qu'une nouveauté arrive."
            )
        } else {
            ""
        }));
        page.set_installers(ModelRc::new(VecModel::from(
            self.installers
                .iter()
                .filter(|f| {
                    q.is_empty()
                        || format!("{} {}", f.name, f.id.as_deref().unwrap_or(""))
                            .to_lowercase()
                            .contains(&q)
                })
                .map(|f| self.installer_row(f))
                .collect::<Vec<_>>(),
        )));
        self.detail(ui);
    }

    fn row(&self, a: &ScannedApp) -> SwRow {
        let view = self.view.as_ref();
        let key = a.package.key();
        let policy = view.and_then(|v| policy_of(v, a));
        let mut sub = format!(
            "{} · {}",
            a.package.publisher.as_deref().unwrap_or(&a.package.id),
            manager_label(&a.package.manager)
        );
        if !a.also_in.is_empty() {
            let others = a
                .also_in
                .iter()
                .map(|m| manager_label(m))
                .collect::<Vec<_>>()
                .join(", ");
            sub.push_str(&tr!(
                format!(" (also in {others})"),
                format!(" (aussi dans {others})")
            ));
        }
        let (badge, ignored) = match policy {
            Some(Policy::Major { major }) => (
                tr!(
                    format!("Stays on {major}.x"),
                    format!("Reste sur la {major}.x")
                ),
                false,
            ),
            Some(Policy::Ignore) => (tr!("Ignored", "Ignorée").to_owned(), true),
            _ => (String::new(), false),
        };
        let (action, line) = match self.phases.get(&key) {
            Some(Phase::Running(l)) => (2, l.clone()),
            Some(Phase::Done {
                ok: true, wizard, ..
            }) => (if *wizard { 4 } else { 3 }, String::new()),
            Some(Phase::Done {
                ok: false, line, ..
            }) => (5, line.clone()),
            None if policy::wants_update(a, policy) && a.package.can_upgrade => (1, String::new()),
            None => (0, String::new()),
        };
        let (letters, hue) = initials(&a.package.name);
        let icon = self.icon_of(&a.package.name);
        SwRow {
            key: ss(key),
            name: ss(&a.package.name),
            sub: ss(sub),
            initials: ss(letters),
            hue,
            has_icon: icon.is_some(),
            icon: icon.unwrap_or_default(),
            badge: ss(badge),
            badge_ignored: ignored,
            installed: ss(a.package.installed_version.as_deref().unwrap_or("?")),
            available: ss(if a.has_update {
                a.package.available_version.as_deref().unwrap_or("")
            } else {
                ""
            }),
            action,
            line: ss(line),
            can_wizard: a.package.manager == "winget",
        }
    }

    fn installer_row(&self, f: &InstallerFile) -> InstallerRow {
        let app =
            f.id.as_ref()
                .and_then(|id| self.apps().iter().find(|a| &a.package.id == id));
        let name = app
            .map(|a| a.package.name.clone())
            .or_else(|| f.id.clone())
            .unwrap_or_else(|| f.name.clone());
        let (letters, hue) = initials(&name);
        let icon = app.and_then(|a| self.icon_of(&a.package.name));
        InstallerRow {
            path: ss(&f.path),
            name: ss(&name),
            file: ss(&f.name),
            meta: ss(format!(
                "{} · {}",
                bytes(f.bytes),
                ago(now_ms().saturating_sub(f.modified_ms))
            )),
            initials: ss(letters),
            hue,
            has_icon: icon.is_some(),
            icon: icon.unwrap_or_default(),
        }
    }

    /// The selected app's panel.
    fn detail(&self, ui: &AppWindow) {
        let page = self.page(ui);
        let key = page.get_selected().to_string();
        let Some(a) = self.find(&key) else {
            if !key.is_empty() {
                page.set_selected(SharedString::new());
            }
            return;
        };
        let view = self.view.as_ref();
        let policy = view
            .and_then(|v| policy_of(v, a))
            .cloned()
            .unwrap_or(Policy::Latest);
        let installed = a.package.installed_version.clone();
        let major = installed.as_deref().and_then(policy::major_of);
        page.set_d_name(ss(&a.package.name));
        page.set_d_publisher(ss(a.package.publisher.as_deref().unwrap_or(&a.package.id)));
        let (letters, hue) = initials(&a.package.name);
        let icon = self.icon_of(&a.package.name);
        page.set_d_initials(ss(letters));
        page.set_d_hue(hue);
        page.set_d_has_icon(icon.is_some());
        page.set_d_icon(icon.unwrap_or_default());
        page.set_d_installed(ss(installed
            .as_deref()
            .unwrap_or(tr!("Unknown", "Inconnue"))));
        page.set_d_available(ss(a
            .package
            .available_version
            .as_deref()
            .unwrap_or(tr!("Up to date", "À jour"))));
        page.set_d_manager(ss(manager_label(&a.package.manager)));
        page.set_d_package(ss(&a.package.id));
        // The rule: always latest, stay on a major (when there is one), ignore.
        let shown_major = match &policy {
            Policy::Major { major } => Some(major.clone()),
            _ => major.clone(),
        };
        let mut items = vec![ss(tr!("Always latest", "Toujours à jour"))];
        if let Some(m) = &shown_major {
            items.push(ss(tr!(
                format!("Stay on {m}.x"),
                format!("Rester sur la {m}.x")
            )));
        }
        items.push(ss(tr!("Ignore", "Ignorer")));
        let has_major = shown_major.is_some();
        page.set_d_policies(ModelRc::new(VecModel::from(items)));
        page.set_d_policy(match policy {
            Policy::Latest => 0,
            Policy::Major { .. } => 1,
            Policy::Ignore => {
                if has_major {
                    2
                } else {
                    1
                }
            }
        });
        page.set_d_rule_hint(ss(match policy {
            Policy::Major { .. } => tr!(
                "Only updates within this major version are offered — useful for long-term-support releases.",
                "Seules les mises à jour de cette version majeure sont proposées\u{a0}: pratique pour les versions à support étendu."
            ),
            Policy::Ignore => tr!(
                "Vigil won't offer or announce updates for this app.",
                "Vigil ne proposera ni n'annoncera de mise à jour pour cette application."
            ),
            Policy::Latest => tr!("Vigil offers every new version.", "Vigil propose chaque nouvelle version."),
        }));
        page.set_d_can_upgrade(a.package.can_upgrade);
        let phase = self.phases.get(&key);
        let running = matches!(phase, Some(Phase::Running(_)));
        page.set_d_running(running);
        let label = match &policy {
            Policy::Major { major }
                if a.has_update
                    && a.package
                        .available_version
                        .as_deref()
                        .and_then(policy::major_of)
                        .as_deref()
                        != Some(major.as_str()) =>
            {
                tr!(
                    format!("Update within {major}.x"),
                    format!("Mettre à jour dans la {major}.x")
                )
            }
            Policy::Ignore => String::new(),
            _ if a.has_update => match &a.package.available_version {
                Some(v) => tr!(
                    format!("Update to {v}"),
                    format!("Mettre à jour vers la {v}")
                ),
                None => tr!(
                    "Update to the latest version",
                    "Mettre à jour vers la dernière version"
                )
                .into(),
            },
            _ => String::new(),
        };
        page.set_d_upgrade_label(ss(label));
        let (line, tone, failed) = match phase {
            Some(Phase::Running(l)) => (l.clone(), 0, false),
            Some(Phase::Done { ok, line, .. }) => (line.clone(), if *ok { 1 } else { 2 }, !ok),
            None => (String::new(), 0, false),
        };
        page.set_d_phase(ss(line));
        page.set_d_phase_tone(tone);
        page.set_d_wizard_tip(failed && a.package.manager == "winget");
        match &self.versions {
            None => page.set_d_versions_state(0),
            Some(list) if list.is_empty() => page.set_d_versions_state(2),
            Some(list) => {
                page.set_d_versions_state(1);
                let mut items = vec![ss(tr!("Latest", "La dernière"))];
                items.extend(list.iter().map(ss));
                let model = page.get_d_versions();
                if model.row_count() != items.len() {
                    page.set_d_versions(ModelRc::new(VecModel::from(items)));
                }
            }
        }
        page.set_d_task(ss(&self.task));
        let installer = self.installer_for(a);
        page.set_d_installer_section(
            a.package.manager == "winget" && (a.has_update || installer.is_some()),
        );
        page.set_d_installer_name(ss(installer.map_or("", |f| f.name.as_str())));
        page.set_d_fields_loading(self.fields.is_none());
        let fields = self.fields.clone().unwrap_or_default();
        let is_link = |v: &str| v.starts_with("http://") || v.starts_with("https://");
        page.set_d_fields(ModelRc::new(VecModel::from(
            fields
                .iter()
                .filter(|f| !is_link(&f.value))
                .take(12)
                .map(|f| SwField {
                    label: ss(&f.label),
                    value: ss(&f.value),
                })
                .collect::<Vec<_>>(),
        )));
        page.set_d_links(ModelRc::new(VecModel::from(
            fields
                .iter()
                .filter(|f| is_link(&f.value))
                .map(|f| SwField {
                    label: ss(&f.label),
                    value: ss(&f.value),
                })
                .collect::<Vec<_>>(),
        )));
    }

    fn installer_for(&self, a: &ScannedApp) -> Option<&InstallerFile> {
        self.installers
            .iter()
            .find(|f| f.id.as_deref() == Some(a.package.id.as_str()))
    }

    // ---------- actions ----------

    fn select(&mut self, ui: &AppWindow, key: &str) {
        self.page(ui).set_selected(ss(key));
        self.fields = None;
        self.versions = None;
        self.task.clear();
        self.page(ui).set_d_version(0);
        self.detail_req += 1;
        let req = self.detail_req;
        let Some(a) = self.find(key).cloned() else {
            self.render(ui);
            return;
        };
        self.render(ui);
        if mock::enabled() {
            let fields = mock_admin::details(&a);
            slint::Timer::single_shot(Duration::from_millis(300), move || {
                with(|p| {
                    if p.detail_req == req {
                        p.fields = Some(fields);
                        p.redraw();
                    }
                });
            });
            return;
        }
        let ui = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let fields =
                app_software::software_details(a.package.manager.clone(), a.package.id.clone())
                    .await
                    .unwrap_or_default();
            let _ = ui.upgrade_in_event_loop(move |_| {
                with(|p| {
                    if p.detail_req == req {
                        p.fields = Some(fields);
                        p.redraw();
                    }
                });
            });
        });
    }

    fn set_policy(&mut self, ui: &AppWindow, index: i32) {
        let key = self.page(ui).get_selected().to_string();
        let Some(a) = self.find(&key).cloned() else {
            return;
        };
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let current = view.settings.policies.get(&key).cloned();
        let major = match &current {
            Some(Policy::Major { major }) => Some(major.clone()),
            _ => a
                .package
                .installed_version
                .as_deref()
                .and_then(policy::major_of),
        };
        let policy = match (index, &major) {
            (0, _) => Policy::Latest,
            (1, Some(m)) => Policy::Major { major: m.clone() },
            _ => Policy::Ignore,
        };
        if policy == Policy::Latest {
            view.settings.policies.remove(&key);
        } else {
            view.settings.policies.insert(key.clone(), policy.clone());
        }
        let stored = (policy != Policy::Latest).then_some(policy);
        if mock::enabled() {
            mock_admin::set_policy(&key, stored);
        } else {
            app_software::software_set_policy(key, stored, self.ctx.clone());
        }
        self.render(ui);
    }

    /// Updates one app off the UI thread. For "stay on a major", the worker
    /// first asks which builds exist; with none newer, nothing is installed.
    fn upgrade(&mut self, key: &str, target: Target) {
        let Some(a) = self.find(key).cloned() else {
            self.after_upgrade(key);
            return;
        };
        let key = key.to_owned();
        self.phases.insert(
            key.clone(),
            Phase::Running(tr!("Starting…", "Démarrage…").into()),
        );
        self.redraw();
        let ui = self.ui.clone();
        let line_key = key.clone();
        let on_line = move |line: String| {
            let k = line_key.clone();
            let _ = ui.upgrade_in_event_loop(move |_| {
                with(|p| {
                    if matches!(p.phases.get(&k), Some(Phase::Running(_))) {
                        p.phases.insert(k, Phase::Running(line));
                        p.redraw();
                    }
                });
            });
        };
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        std::thread::Builder::new()
            .name("vigil-upgrade".into())
            .spawn(move || {
                let version = match target {
                    Target::Latest => None,
                    Target::Version(v) => Some(v),
                    Target::WithinMajor(major) => {
                        let list = if mock::enabled() {
                            mock_admin::versions(&a)
                        } else {
                            vigil_app::rt::block_on(app_software::software_versions(
                                a.package.manager.clone(),
                                a.package.id.clone(),
                            ))
                            .unwrap_or_default()
                        };
                        match policy::latest_of_major(&list, &major, a.package.installed_version.as_deref()) {
                            Some(v) => Some(v),
                            None => {
                                let available = a.package.available_version.clone().unwrap_or_default();
                                let note = tr!(
                                    format!("No newer {major}.x build is available. {available} is a new major version."),
                                    format!("Aucune version {major}.x plus récente n'est disponible. La {available} est une nouvelle version majeure.")
                                );
                                let _ = ui.upgrade_in_event_loop(move |_| {
                                    with(|p| {
                                        p.phases.remove(&key);
                                        p.task = note;
                                        p.redraw();
                                        p.after_upgrade(&key);
                                    });
                                });
                                return;
                            }
                        }
                    }
                };
                let (ok, last) = if mock::enabled() {
                    let mut last = String::new();
                    for l in mock_admin::upgrade_lines() {
                        std::thread::sleep(Duration::from_millis(350));
                        last = l.to_owned();
                        on_line(last.clone());
                    }
                    (true, last)
                } else {
                    let last = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
                    let keep = last.clone();
                    let channel = Channel::new(move |l: String| {
                        if let Ok(mut k) = keep.lock() {
                            k.clone_from(&l);
                        }
                        on_line(l);
                    });
                    let result = vigil_app::rt::block_on(app_software::software_upgrade(
                        a.package.manager.clone(),
                        a.package.id.clone(),
                        a.package.name.clone(),
                        version.clone(),
                        channel,
                        ctx,
                    ));
                    let last = last.lock().map(|l| l.clone()).unwrap_or_default();
                    match result {
                        Ok(ok) => (ok, last),
                        Err(e) => (false, e),
                    }
                };
                let _ = ui.upgrade_in_event_loop(move |_| {
                    with(|p| {
                        let line = if ok {
                            tr!("Updated", "À jour").to_owned()
                        } else if last.is_empty() {
                            tr!("Failed", "Échec").to_owned()
                        } else {
                            last
                        };
                        p.phases.insert(key.clone(), Phase::Done { ok, wizard: false, line });
                        if ok {
                            p.optimistic(&key, version.as_deref());
                        }
                        p.redraw();
                        p.after_upgrade(&key);
                    });
                });
            })
            .ok();
    }

    /// Update all: the next app once one is done.
    fn after_upgrade(&mut self, key: &str) {
        let Some(all) = self.all.as_mut() else { return };
        if all.queue.first().map(String::as_str) != Some(key) {
            return;
        }
        all.queue.remove(0);
        all.done += 1;
        self.next_of_all();
    }

    /// Shows the new version until the next check confirms it.
    fn optimistic(&mut self, key: &str, version: Option<&str>) {
        if mock::enabled() {
            mock_admin::updated(key, version);
        }
        let Some(scan) = self.view.as_mut().and_then(|v| v.scan.as_mut()) else {
            return;
        };
        if let Some(a) = scan.apps.iter_mut().find(|a| a.package.key() == key) {
            a.package.installed_version = version
                .map(Into::into)
                .or_else(|| a.package.available_version.clone());
            a.has_update = false;
            if version.is_none() {
                a.package.available_version = None;
            }
        }
    }

    /// For installers that can't run silently: open the app's own wizard.
    fn wizard(&mut self, key: &str, version: Option<String>) {
        let Some(a) = self.find(key).cloned() else {
            return;
        };
        let key = key.to_owned();
        self.phases.insert(
            key.clone(),
            Phase::Running(
                tr!(
                    "Getting the installer…",
                    "Récupération du programme d'installation…"
                )
                .into(),
            ),
        );
        self.redraw();
        let ui = self.ui.clone();
        let line_key = key.clone();
        let on_line = move |line: String| {
            let k = line_key.clone();
            let _ = ui.upgrade_in_event_loop(move |_| {
                with(|p| {
                    p.phases.insert(k, Phase::Running(line));
                    p.redraw();
                });
            });
        };
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        std::thread::Builder::new()
            .name("vigil-installer".into())
            .spawn(move || {
                let result = if mock::enabled() {
                    for l in mock_admin::upgrade_lines().into_iter().take(4) {
                        std::thread::sleep(Duration::from_millis(350));
                        on_line(l.to_owned());
                    }
                    Ok(())
                } else {
                    vigil_app::rt::block_on(app_software::software_install_interactive(
                        a.package.id.clone(),
                        Some(a.package.name.clone()),
                        version,
                        Channel::new(on_line),
                        ctx,
                    ))
                };
                let _ = ui.upgrade_in_event_loop(move |_| {
                    with(|p| {
                        let phase = match result {
                            Ok(()) => Phase::Done {
                                ok: true,
                                wizard: true,
                                line: tr!(
                                    "Installer opened — finish it in its window, then press Check now.",
                                    "Programme d'installation ouvert\u{a0}: terminez-le dans sa fenêtre, puis cliquez sur «\u{a0}Vérifier maintenant\u{a0}»."
                                )
                                .into(),
                            },
                            Err(e) => Phase::Done { ok: false, wizard: false, line: e },
                        };
                        p.phases.insert(key, phase);
                        p.load_installers();
                    });
                });
            })
            .ok();
    }

    fn download_only(&mut self, ui: &AppWindow) {
        let key = self.page(ui).get_selected().to_string();
        let Some(a) = self.find(&key).cloned() else {
            return;
        };
        let version = self.chosen_version(ui);
        self.task = tr!("Downloading…", "Téléchargement…").into();
        self.render(ui);
        let weak = self.ui.clone();
        let on_line = move |line: String| {
            let _ = weak.upgrade_in_event_loop(move |_| {
                with(|p| {
                    p.task = line;
                    p.redraw();
                });
            });
        };
        let ctx = self.ctx.clone();
        let weak = self.ui.clone();
        std::thread::Builder::new()
            .name("vigil-download".into())
            .spawn(move || {
                let result = if mock::enabled() {
                    for l in mock_admin::upgrade_lines().into_iter().take(4) {
                        std::thread::sleep(Duration::from_millis(350));
                        on_line(l.to_owned());
                    }
                    Ok(String::new())
                } else {
                    vigil_app::rt::block_on(app_software::software_download(
                        a.package.id.clone(),
                        version,
                        Channel::new(on_line),
                        ctx,
                    ))
                };
                let _ = weak.upgrade_in_event_loop(move |_| {
                    with(|p| {
                        p.task = match result {
                            Ok(_) => tr!("Download: done", "Téléchargement terminé").into(),
                            Err(e) => e,
                        };
                        p.load_installers();
                    });
                });
            })
            .ok();
    }

    fn chosen_version(&self, ui: &AppWindow) -> Option<String> {
        let i = self.page(ui).get_d_version();
        (i > 0)
            .then(|| self.versions.as_ref()?.get(i as usize - 1).cloned())
            .flatten()
    }

    fn load_versions(&mut self, ui: &AppWindow) {
        let key = self.page(ui).get_selected().to_string();
        let Some(a) = self.find(&key).cloned() else {
            return;
        };
        let req = self.detail_req;
        if mock::enabled() {
            self.versions = Some(mock_admin::versions(&a));
            self.render(ui);
            return;
        }
        let weak = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let list =
                app_software::software_versions(a.package.manager.clone(), a.package.id.clone())
                    .await
                    .unwrap_or_default();
            let _ = weak.upgrade_in_event_loop(move |_| {
                with(|p| {
                    if p.detail_req == req {
                        p.versions = Some(list);
                        p.redraw();
                    }
                });
            });
        });
    }

    /// The panel's main button: the latest, or the newest of the pinned major.
    fn detail_upgrade(&mut self, ui: &AppWindow) {
        let key = self.page(ui).get_selected().to_string();
        let Some(a) = self.find(&key).cloned() else {
            return;
        };
        self.task.clear();
        let target = match self.view.as_ref().and_then(|v| policy_of(v, &a)).cloned() {
            Some(Policy::Major { major })
                if a.package
                    .available_version
                    .as_deref()
                    .and_then(policy::major_of)
                    .as_deref()
                    != Some(major.as_str()) =>
            {
                Target::WithinMajor(major)
            }
            _ => Target::Latest,
        };
        self.upgrade(&key, target);
    }

    /// Like Ressac: one at a time, following each app's rule.
    fn upgrade_all(&mut self) {
        let queue: Vec<String> = self
            .offered()
            .into_iter()
            .filter(|a| a.package.can_upgrade)
            .map(|a| a.package.key())
            .collect();
        if queue.is_empty() || self.all.is_some() {
            return;
        }
        self.all = Some(AllProgress {
            done: 0,
            total: queue.len(),
            current: String::new(),
            queue,
        });
        self.next_of_all();
    }

    fn next_of_all(&mut self) {
        let Some(key) = self.all.as_ref().and_then(|a| a.queue.first().cloned()) else {
            self.all = None;
            self.scan();
            return;
        };
        let Some(a) = self.find(&key).cloned() else {
            self.after_upgrade(&key);
            return;
        };
        if let Some(all) = self.all.as_mut() {
            all.current = a.package.name.clone();
        }
        let target = match self.view.as_ref().and_then(|v| policy_of(v, &a)).cloned() {
            Some(Policy::Major { major }) => Target::WithinMajor(major),
            _ => Target::Latest,
        };
        self.upgrade(&key, target);
    }

    fn run_installer(&mut self, path: String) {
        if mock::enabled() {
            return;
        }
        match app_software::software_run_installer(path, self.ctx.clone()) {
            Ok(()) => self.error.clear(),
            Err(e) => self.error = e,
        }
        self.redraw();
    }
}

pub fn install(ctx: Ctx, ui: &AppWindow) {
    let rows = Rc::new(VecModel::default());
    let page = ui.global::<UpdatesPage>();
    page.set_rows(ModelRc::from(rows.clone()));
    PAGE.with(|p| {
        *p.borrow_mut() = Some(Page {
            ctx,
            ui: ui.as_weak(),
            view: None,
            scanning: false,
            rows,
            phases: HashMap::new(),
            all: None,
            icons: HashMap::new(),
            icons_asked: false,
            installers: Vec::new(),
            error: String::new(),
            fields: None,
            detail_req: 0,
            versions: None,
            task: String::new(),
            sources: Vec::new(),
        })
    });
    let weak = ui.as_weak();
    let on = move |f: fn(&mut Page, &AppWindow)| {
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                with(|p| f(p, &ui));
            }
        }
    };
    page.on_tab_changed({
        let f = on(|p, ui| {
            if p.page(ui).get_tab() == 3 {
                p.load_installers();
            }
            p.render(ui);
        });
        move |_| f()
    });
    page.on_query_changed({
        let f = on(|p, ui| p.render(ui));
        move |_| f()
    });
    page.on_check_now(|| {
        with(|p| p.scan());
    });
    page.on_upgrade_all(|| {
        with(|p| p.upgrade_all());
    });
    page.on_policy_changed({
        let weak = ui.as_weak();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                with(|p| p.set_policy(&ui, i));
            }
        }
    });
    page.on_select({
        let weak = ui.as_weak();
        move |key| {
            if let Some(ui) = weak.upgrade() {
                with(|p| p.select(&ui, &key));
            }
        }
    });
    page.on_upgrade(|key| {
        with(|p| p.upgrade(&key, Target::Latest));
    });
    page.on_wizard(|key| {
        with(|p| p.wizard(&key, None));
    });
    page.on_detail_upgrade(on(|p, ui| p.detail_upgrade(ui)));
    page.on_detail_wizard(on(|p, ui| {
        let key = p.page(ui).get_selected().to_string();
        let version = p.chosen_version(ui);
        p.wizard(&key, version);
    }));
    page.on_load_versions(on(|p, ui| p.load_versions(ui)));
    page.on_install_version(on(|p, ui| {
        let key = p.page(ui).get_selected().to_string();
        if let Some(v) = p.chosen_version(ui) {
            p.upgrade(&key, Target::Version(v));
        }
    }));
    page.on_download_only(on(|p, ui| p.download_only(ui)));
    page.on_run_installer(|path| {
        with(|p| p.run_installer(path.to_string()));
    });
    page.on_run_detail_installer(on(|p, ui| {
        let key = p.page(ui).get_selected().to_string();
        let path = p
            .find(&key)
            .and_then(|a| p.installer_for(a))
            .map(|f| f.path.clone());
        if let Some(path) = path {
            p.run_installer(path);
        }
    }));
    page.on_open_downloads(|| {
        with(|p| {
            if !mock::enabled() {
                let _ = app_software::software_open_downloads(p.ctx.clone());
            }
        });
    });
    page.on_s_opened(on(|p, ui| {
        p.page(ui).set_s_message(SharedString::new());
        p.settings_to_ui(ui);
    }));
    page.on_s_changed(on(|p, ui| p.settings_changed(ui)));
    page.on_s_empty(on(|p, ui| p.empty_downloads(ui)));
    page.on_s_source({
        let weak = ui.as_weak();
        move |i, on| {
            if let Some(ui) = weak.upgrade() {
                with(|p| p.source_changed(&ui, i.max(0) as usize, on));
            }
        }
    });
    page.on_open_link(|url| {
        if !mock::enabled() {
            let _ = app_software::software_open_url(url.to_string());
        }
    });
}

pub fn open() {
    with(|p| p.open());
}

/// A background check finished (or the settings changed elsewhere).
pub fn on_scan() {
    with(|p| p.load_state(false));
}

pub fn relabel(ui: &AppWindow) {
    with(|p| p.render(ui));
}

const INTERVALS: [u32; 5] = [60, 180, 360, 720, 1440];

impl Page {
    /// Settings › Updates, from the stored settings.
    fn settings_to_ui(&mut self, ui: &AppWindow) {
        let page = self.page(ui);
        let (settings, sources, dir, stats) = if mock::enabled() {
            let v = mock_admin::software_view();
            (
                v.settings,
                v.sources,
                v.download_dir,
                mock_admin::download_stats(),
            )
        } else {
            let settings = self.ctx.state::<SoftwareState>().settings();
            // Which package managers are installed is known once the page
            // state was read (it runs them): read it now if needed.
            let sources = match self.view.as_ref() {
                Some(v) => v.sources.clone(),
                None => {
                    self.load_state(false);
                    Vec::new()
                }
            };
            let stats = app_software::software_download_stats(self.ctx.clone());
            (settings, sources, stats.path.clone(), stats)
        };
        let bg = &settings.background;
        page.set_s_background(bg.enabled);
        page.set_s_notify(bg.notify);
        page.set_s_interval(
            INTERVALS
                .iter()
                .position(|m| *m == bg.interval_minutes)
                .unwrap_or(2) as i32,
        );
        page.set_s_sources(ModelRc::new(VecModel::from(
            sources
                .iter()
                .map(|src| SourceRow {
                    label: ss(manager_label(src.id)),
                    hint: ss(if src.available {
                        tr!("Installed on this PC", "Installé sur ce PC").to_owned()
                    } else {
                        let more = if src.id == "choco" {
                            " — chocolatey.org"
                        } else {
                            ""
                        };
                        format!("{}{more}", tr!("Not installed", "Non installé"))
                    }),
                    on: src.available && settings.sources.get(src.id) != Some(&false),
                    available: src.available,
                })
                .collect::<Vec<_>>(),
        )));
        page.set_s_dir(ss(if stats.path.is_empty() {
            dir
        } else {
            stats.path.clone()
        }));
        let s = if stats.files > 1 { "s" } else { "" };
        let size = bytes(stats.bytes);
        page.set_s_stats(ss(tr!(
            format!("{} file{s} · {size}", stats.files),
            format!("{} fichier{s} · {size}", stats.files)
        )));
        page.set_s_can_empty(stats.files > 0);
        self.sources = sources.iter().map(|s| s.id).collect();
    }

    fn settings_changed(&mut self, ui: &AppWindow) {
        let page = self.page(ui);
        let background = BackgroundCheck {
            enabled: page.get_s_background(),
            interval_minutes: INTERVALS[page.get_s_interval().clamp(0, 4) as usize],
            notify: page.get_s_notify(),
        };
        if let Some(v) = self.view.as_mut() {
            v.settings.background = background.clone();
        }
        if mock::enabled() {
            mock_admin::set_settings(|s| s.background = background);
        } else {
            app_software::software_set_background(background, self.ctx.clone());
        }
    }

    fn source_changed(&mut self, ui: &AppWindow, index: usize, on: bool) {
        let Some(id) = self.sources.get(index).copied() else {
            return;
        };
        let mut sources = self
            .view
            .as_ref()
            .map(|v| v.settings.sources.clone())
            .unwrap_or_default();
        sources.insert(id.to_owned(), on);
        if let Some(v) = self.view.as_mut() {
            v.settings.sources = sources.clone();
        }
        if mock::enabled() {
            mock_admin::set_settings(|s| s.sources = sources);
        } else {
            app_software::software_set_sources(sources, self.ctx.state::<SoftwareState>());
        }
        self.settings_to_ui(ui);
    }

    fn empty_downloads(&mut self, ui: &AppWindow) {
        let message = if mock::enabled() {
            tr!(
                format!("Freed {}", bytes(412 * 1024 * 1024)),
                format!("{} libérés", bytes(412 * 1024 * 1024))
            )
        } else {
            match app_software::software_clean_downloads(self.ctx.clone()) {
                Ok(freed) => tr!(
                    format!("Freed {}", bytes(freed)),
                    format!("{} libérés", bytes(freed))
                ),
                Err(e) => e,
            }
        };
        self.page(ui).set_s_message(ss(message));
        self.settings_to_ui(ui);
        self.load_installers();
    }
}

/// Apps with updates and the per-app rules, as the web Updates page hands
/// them to the AI context.
fn publish(view: &SoftwareView) {
    crate::assistant::context("software", || {
        let apps = view
            .scan
            .as_ref()
            .map(|s| serde_json::json!(s.apps))
            .unwrap_or_else(|| serde_json::json!([]));
        serde_json::json!({ "apps": apps, "policies": view.settings.policies })
    });
}

/// The Updates page's data for the AI assistant's context.
pub fn publish_context() {
    with(|p| {
        if let Some(view) = &p.view {
            publish(view);
        }
    });
}
