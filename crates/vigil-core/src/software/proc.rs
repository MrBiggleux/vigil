//! Exécution des gestionnaires de paquets en ligne de commande.
//!
//! Mutualisé entre les sources : winget, Chocolatey et Scoop sont tous des
//! exécutables qu'on lance, dont on lit la sortie, et qui ne doivent JAMAIS
//! faire clignoter une fenêtre de console sous le nez de l'utilisateur.
//!
//! Volontairement sans dépendance à Tauri : le suivi de progression passe par
//! une closure (`on_line`) et non par un `AppHandle`. C'est ce qui permet de
//! tester tout le module `sources` avec un simple `cargo test`, et à la
//! couche Tauri de rester le seul endroit qui sait ce qu'est un événement.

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

/// Prépare une commande masquée, prête à être lancée.
pub fn command(program: &str, args: &[&str]) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args);
    hide_console(&mut cmd);
    cmd
}

/// Lance une commande et retourne sa sortie standard.
///
/// Tolérance volontaire sur le code de sortie : winget comme Chocolatey
/// renvoient un code non nul dans des cas parfaitement normaux (« aucune mise
/// à jour disponible », par exemple). On n'échoue donc que si la sortie est
/// vide ET le code non nul — sinon on parse ce qu'on a reçu.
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

/// L'exécutable est-il présent sur la machine ?
///
/// Un simple lancement de `<program> <version_arg>` : c'est la seule méthode
/// fiable multiplateforme (chercher dans le PATH à la main rate les alias
/// d'exécution d'application de Windows, dont winget lui-même fait partie).
pub fn is_installed(program: &str, version_arg: &str) -> bool {
    command(program, &[version_arg])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Lance une commande en relayant sa sortie au fil de l'eau.
///
/// Le découpage se fait sur `\r` **et** `\n` : les barres de progression se
/// rafraîchissent par retour chariot sans passer à la ligne, et sans ça on
/// n'afficherait rien avant la toute fin. Les lignes vides ou réduites au
/// spinner sont écartées.
///
/// Retourne `true` si le processus s'est terminé avec succès.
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
    // Dernier fragment sans fin de ligne (état final de la barre)
    if !acc.is_empty() {
        let line = clean_line(&String::from_utf8_lossy(&acc));
        if !line.is_empty() {
            on_line(&line);
        }
    }

    let status = child.wait().map_err(|e| e.to_string())?;
    Ok(status.success())
}

/// Nettoie une ligne de progression (caractères de contrôle, spinner).
/// La tabulation est préservée : certaines sorties s'en servent pour séparer
/// des valeurs, et les retirer collerait les mots entre eux.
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
    fn spinner_et_lignes_vides_sont_ecartes() {
        assert_eq!(clean_line("  \\  "), "");
        assert_eq!(clean_line("---"), "");
        assert_eq!(clean_line(""), "");
        assert_eq!(
            clean_line("  Téléchargement… 42 %  "),
            "Téléchargement… 42 %"
        );
    }

    #[test]
    fn caracteres_de_controle_retires() {
        assert_eq!(clean_line("abc\u{8}\u{8}def"), "abcdef");
    }
}
