//! Line charts: values → SVG-like path commands in a 1000 × 1000 box, plus
//! round scales. Slint stretches the box to the plot area.

/// A round number ≥ v: 1, 2, 2.5, 5 × 10ⁿ.
pub fn nice_ceil(v: f64) -> f64 {
    if v <= 0.0 {
        return 1.0;
    }
    let p = 10f64.powf(v.log10().floor());
    for m in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if m * p >= v {
            return m * p;
        }
    }
    10.0 * p
}

/// A round number of bytes ≥ v, so the ticks read 1, 2, 4, 8 GB.
pub fn nice_bytes_ceil(v: f64) -> f64 {
    if v <= 0.0 {
        return 1024.0;
    }
    let p = 1024f64.powf((v.ln() / 1024f64.ln()).floor());
    for m in [
        1.0, 2.0, 4.0, 8.0, 16.0, 20.0, 40.0, 80.0, 100.0, 200.0, 400.0, 800.0, 1024.0,
    ] {
        if m * p >= v {
            return m * p;
        }
    }
    1024.0 * p
}

/// Path commands for one series (gaps where a value is missing).
pub fn path(values: &[Option<f64>], top: f64) -> String {
    let n = values.len();
    let mut out = String::with_capacity(n * 14);
    let mut pen = false;
    for (i, v) in values.iter().enumerate() {
        let Some(v) = v else {
            pen = false;
            continue;
        };
        let x = if n <= 1 {
            1000.0
        } else {
            i as f64 * 1000.0 / (n - 1) as f64
        };
        let y = 1000.0 - (v.min(top).max(0.0) / top) * 1000.0;
        out.push_str(if pen { "L" } else { "M" });
        out.push_str(&format!("{x:.1} {y:.1} "));
        pen = true;
    }
    out
}

/// Like [`path`], cut into dashes along x (in the 1000-wide box): `on`
/// units drawn, `off` units skipped. Slint's Path has no dash pattern.
pub fn dashed_path(values: &[Option<f64>], top: f64, on: f64, off: f64) -> String {
    let n = values.len();
    let at = |i: usize, v: f64| {
        let x = if n <= 1 {
            1000.0
        } else {
            i as f64 * 1000.0 / (n - 1) as f64
        };
        (x, 1000.0 - (v.min(top).max(0.0) / top) * 1000.0)
    };
    let mut out = String::with_capacity(n * 16);
    // Where we are in the pattern: drawing or not, and what is left of it.
    let (mut drawing, mut left) = (true, on);
    let mut pen = false;
    for i in 1..n {
        let (Some(a), Some(b)) = (values[i - 1], values[i]) else {
            pen = false;
            continue;
        };
        let ((x0, y0), (x1, y1)) = (at(i - 1, a), at(i, b));
        let dx = x1 - x0;
        let mut done = 0.0;
        while done < dx {
            let step = left.min(dx - done);
            let (xa, ya) = (x0 + done, y0 + (y1 - y0) * done / dx);
            let (xb, yb) = (x0 + done + step, y0 + (y1 - y0) * (done + step) / dx);
            if drawing {
                if !pen {
                    out.push_str(&format!("M{xa:.1} {ya:.1} "));
                }
                out.push_str(&format!("L{xb:.1} {yb:.1} "));
                pen = true;
            }
            done += step;
            left -= step;
            if left <= 1e-9 {
                drawing = !drawing;
                left = if drawing { on } else { off };
                pen = false;
            }
        }
    }
    out
}

/// Position (0 top – 1 bottom) of a value on the scale.
pub fn y(v: f64, top: f64) -> f32 {
    (1.0 - (v.min(top).max(0.0) / top)) as f32
}

/// Five tick labels from the top of the scale down to 0.
pub fn ticks(top: f64, format: impl Fn(f64) -> String) -> Vec<String> {
    [1.0, 0.75, 0.5, 0.25, 0.0]
        .iter()
        .map(|f| format(top * f))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_break_on_gaps() {
        let p = path(&[Some(0.0), Some(50.0), None, Some(100.0)], 100.0);
        assert_eq!(p, "M0.0 1000.0 L333.3 500.0 M1000.0 0.0 ");
    }

    #[test]
    fn dashes_alternate() {
        let p = dashed_path(&[Some(0.0), Some(0.0)], 100.0, 400.0, 200.0);
        assert_eq!(p, "M0.0 1000.0 L400.0 1000.0 M600.0 1000.0 L1000.0 1000.0 ");
    }

    #[test]
    fn scales_are_round() {
        assert_eq!(nice_ceil(73.0), 100.0);
        assert_eq!(nice_ceil(2.2), 2.5);
        assert_eq!(
            nice_bytes_ceil(3.5 * 1024.0 * 1024.0 * 1024.0),
            4.0 * 1024.0 * 1024.0 * 1024.0
        );
    }
}
