//! Preferences of the native window only (column widths, sort), next to the
//! services' own settings in the data folder.

use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prefs {
    pub widths: [f32; 5],
    /// Process table sort: column (-1 = tree order) and direction.
    pub proc_sort: i32,
    pub proc_desc: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            widths: [200.0, 64.0, 64.0, 84.0, 84.0],
            proc_sort: -1,
            proc_desc: true,
        }
    }
}

fn file(dir: &Option<PathBuf>) -> Option<PathBuf> {
    dir.as_ref().map(|d| d.join("native-ui.txt"))
}

impl Prefs {
    /// A tiny `key=value` file: no parser needed for six numbers.
    pub fn load(dir: &Option<PathBuf>) -> Self {
        let mut p = Self::default();
        let Some(text) = file(dir).and_then(|f| std::fs::read_to_string(f).ok()) else {
            return p;
        };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "widths" => {
                    let w: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    if w.len() == 5 {
                        p.widths.copy_from_slice(&w);
                    }
                }
                "proc_sort" => p.proc_sort = v.parse().unwrap_or(-1),
                "proc_desc" => p.proc_desc = v == "true",
                _ => {}
            }
        }
        p
    }

    pub fn save(&self, dir: &Option<PathBuf>) {
        let Some(f) = file(dir) else { return };
        let widths: Vec<String> = self.widths.iter().map(|w| w.round().to_string()).collect();
        let _ = std::fs::write(
            f,
            format!(
                "widths={}\nproc_sort={}\nproc_desc={}\n",
                widths.join(","),
                self.proc_sort,
                self.proc_desc
            ),
        );
    }
}
