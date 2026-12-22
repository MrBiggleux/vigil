//! Runs command-line package managers.
//!
//! Shared between the sources: winget, Chocolatey and Scoop are all
//! executables that we start, whose output we read, and which must NEVER make
//! a console window flash in front of the user.
//!
//! Deliberately free of any Tauri dependency: progress goes through a closure
//! (`on_line`), not an `AppHandle`. That is what makes it possible to test the
//! whole module with a plain `cargo test`, and keeps the Tauri layer the only
//! place that knows what an event is.

use std::io::Read;
use std::process::{Command, Stdio};

#[cfg(windows)]
fn hide_console(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_cmd: &mut Command) {}

/// Prepares a hidden command, ready to be started.
pub fn command(program: &str, args: &[&str]) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args);
    hide_console(&mut cmd);
    cmd
}

/// Runs a command and returns its standard output.
///
/// Deliberately tolerant about the exit code: winget and Chocolatey both
/// return a non-zero code in perfectly normal cases ("no update available",
/// for example). So this only fails if the output is empty AND the code is
/// non-zero; otherwise we parse what we got.
pub fn capture(program: &str, args: &[&str]) -> Result<String, String> {
    let output = command(program, args).output().map_err(|e| {
        crate::tr!(
            format!("Could not run {program}: {e}"),
            format!("Impossible de lancer {program}\u{202f}: {e}")
        )
    })?;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if stdout.trim().is_empty() && !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stderr = stderr.trim();
        return Err(crate::tr!(
            format!("{program} failed: {stderr}"),
            format!("{program} a échoué\u{202f}: {stderr}")
        ));
    }
    Ok(stdout)
}

/// Is the executable present on the machine?
///
/// Simply runs `<program> <version_arg>`: it is the only reliable
/// cross-platform way (searching the PATH by hand misses Windows' app
/// execution aliases, which winget itself is).
pub fn is_installed(program: &str, version_arg: &str) -> bool {
    command(program, &[version_arg])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Runs a command and relays its output as it comes.
///
/// Splits on `\r` **and** `\n`: progress bars refresh with a carriage return
/// without moving to the next line, and without this nothing would show until
/// the very end. Lines that are empty or only a spinner are dropped.
///
/// Returns `true` if the process ended successfully.
pub fn stream(program: &str, args: &[&str], on_line: &mut dyn FnMut(&str)) -> Result<bool, String> {
    let mut child = command(program, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| {
            crate::tr!(
                format!("Could not run {program}: {e}"),
                format!("Impossible de lancer {program}\u{202f}: {e}")
            )
        })?;

    let mut stdout = child.stdout.take().ok_or_else(|| {
        crate::tr!(
            format!("No output from {program}"),
            format!("Aucune sortie de {program}")
        )
    })?;

    let mut buf = [0u8; 4096];
    let mut acc: Vec<u8> = Vec::new();
    loop {
        let n = stdout.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        acc.extend_from_slice(&buf[..n]);
        while let Some(pos) = acc.iter().position(|&b| b == b'\r' || b == b'\n') {
            let chunk: Vec<u8> = acc.drain(..=pos).collect();
            let line = clean_line(&String::from_utf8_lossy(&chunk));
            if !line.is_empty() {
                on_line(&line);
            }
        }
    }
    // Last fragment without a line ending (final state of the bar)
    if !acc.is_empty() {
        let line = clean_line(&String::from_utf8_lossy(&acc));
        if !line.is_empty() {
            on_line(&line);
        }
    }

    let status = child.wait().map_err(|e| e.to_string())?;
    Ok(status.success())
}

/// Cleans a progress line (control characters, spinner).
/// Tabs are kept: some outputs use them to separate values, and removing them
/// would glue the words together.
fn clean_line(line: &str) -> String {
    let cleaned: String = line
        .chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .collect();
    let trimmed = cleaned.trim();
    if trimmed
        .chars()
        .all(|c| matches!(c, '-' | '\\' | '|' | '/' | ' '))
    {
        return String::new();
    }
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spinner_and_empty_lines_are_dropped() {
        assert_eq!(clean_line("  \\  "), "");
        assert_eq!(clean_line("---"), "");
        assert_eq!(clean_line(""), "");
        assert_eq!(
            clean_line("  Téléchargement… 42 %  "),
            "Téléchargement… 42 %"
        );
    }

    #[test]
    fn control_characters_are_removed() {
        assert_eq!(clean_line("abc\u{8}\u{8}def"), "abcdef");
    }
}
