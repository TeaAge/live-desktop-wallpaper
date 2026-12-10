//! The command line, with the switches of the Windows program where they make sense.

use std::path::{Path, PathBuf};

use windmill_core::STYLES;

use crate::i18n::tr;

#[derive(Default, Debug, PartialEq)]
pub enum Action {
    /// Run the wallpaper.
    #[default]
    Wallpaper,
    Help,
    Quit,
    Cat,
    /// Pass a word of the control socket to the running wallpaper (the GNOME keybindings).
    Send(String),
    /// The settings window (also without any argument, as on Windows).
    Settings,
    Uninstall,
    Autostart { cat: bool, on: bool },
    /// Make this file or folder the wallpaper.
    SetFile(PathBuf),
}

#[derive(Default, Debug, PartialEq)]
pub struct Args {
    pub action: Action,
    pub options: Options,
}

/// What changes how the wallpaper runs.
#[derive(Default, Debug, PartialEq, Clone)]
pub struct Options {
    /// Start with this windmill style (index).
    pub style: Option<usize>,
    /// Show this instead of the configured wallpaper (a library value or a file).
    pub scene: Option<String>,
    /// Debug: start the windmill as if it had run this many hours.
    pub hours: Option<f64>,
    pub preroll: f64,
}

/// Parse the arguments after the program name.
pub fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    if args.is_empty() {
        a.action = Action::Settings;
    }
    let mut it = args.iter().peekable();
    let number = |name: &str, v: &str| v.replace(',', ".").parse::<f64>().map_err(|_| format!("{name}: {}", tr("Zahl erwartet", "expected a number")));
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} {}", tr("braucht einen Wert", "needs a value")));
        match arg.as_str() {
            "--hintergrund" | "--background" => {}
            "--help" | "-h" | "--hilfe" => a.action = Action::Help,
            "--beenden" | "--quit" => a.action = Action::Quit,
            // What follows is hers (`--beenden`, `--umschalten`): `katze::run` reads it.
            "--katze" => {
                a.action = Action::Cat;
                break;
            }
            "--befehl" | "--command" => a.action = Action::Send(value("--befehl")?),
            "--einstellungen" | "--settings" => a.action = Action::Settings,
            "--deinstallieren" | "--uninstall" => a.action = Action::Uninstall,
            "--autostart" | "--autostart-katze" => {
                let word = it.next_if(|v| matches!(v.as_str(), "an" | "aus" | "on" | "off"));
                let on = word.is_none_or(|v| v == "an" || v == "on");
                a.action = Action::Autostart { cat: arg == "--autostart-katze", on };
            }
            "--stil" | "--style" => {
                let n = number("--stil", &value("--stil")?)? as usize;
                a.options.style = Some(n.clamp(1, STYLES.len()) - 1);
            }
            "--szene" | "--scene" => a.options.scene = Some(value("--szene")?),
            "--stunden" => a.options.hours = Some(number("--stunden", &value("--stunden")?)?),
            "--vorlauf" => a.options.preroll = number("--vorlauf", &value("--vorlauf")?)?,
            other if !other.starts_with('-') && Path::new(other).exists() => {
                let path = std::path::absolute(other).map_err(|e| e.to_string())?;
                a.action = Action::SetFile(path);
            }
            other => return Err(format!("{}: {other}", tr("Unbekannte Option", "Unknown option"))),
        }
    }
    Ok(a)
}

pub fn help() -> String {
    let text = tr(
        "windmill-wallpaper [Optionen] [DATEI]\n\
         Ohne Optionen öffnen sich die Einstellungen.\n\n\
         \x20 --einstellungen      die Einstellungen öffnen\n\
         \x20 --hintergrund        als Hintergrundbild starten\n\
         \x20 --beenden            das laufende Hintergrundbild beenden\n\
         \x20 --befehl WORT        pause, next, sound oder reload an das laufende schicken\n\
         \x20 --stil N             mit Stil N starten\n\
         \x20 --szene X            X zeigen: windmuehle oder eine Datei\n\
         \x20 --stunden H          so starten, als liefe sie schon H Stunden\n\
         \x20 --katze              die Desktop-Katze (--katze --beenden schickt sie weg,\n\
         \x20                      --katze --umschalten in ihr Körbchen und wieder heraus)\n\
         \x20 --autostart [an|aus], --autostart-katze [an|aus]   mit der Sitzung starten\n\
         \x20 --deinstallieren     alles entfernen, auch die Einstellungen\n\
         \x20 DATEI                diese Datei als Hintergrund",
        "windmill-wallpaper [options] [FILE]\n\
         Without options the settings open.\n\n\
         \x20 --settings           open the settings\n\
         \x20 --background         run as the wallpaper\n\
         \x20 --quit               end the running wallpaper\n\
         \x20 --command WORD       send pause, next, sound or reload to the running one\n\
         \x20 --style N            start with style N\n\
         \x20 --scene X            show X: windmuehle or a file\n\
         \x20 --stunden H          start as if it had run for H hours\n\
         \x20 --katze              the desktop cat (--katze --quit sends her away,\n\
         \x20                      --katze --toggle to her basket and out again)\n\
         \x20 --autostart [on|off], --autostart-katze [on|off]   start with the session\n\
         \x20 --uninstall          remove everything, the settings too\n\
         \x20 FILE                 make this file the wallpaper",
    );
    format!("{text}\n\n{} {}", tr("Einstellungen:", "Settings:"), crate::settings::path().display())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Result<Args, String> {
        parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn switches() {
        assert_eq!(run(&[]).unwrap().action, Action::Settings);
        assert_eq!(run(&["--hintergrund"]).unwrap().action, Action::Wallpaper);
        for quit in ["--beenden", "--quit"] {
            assert_eq!(run(&[quit]).unwrap().action, Action::Quit);
        }
        assert_eq!(run(&["--katze"]).unwrap().action, Action::Cat);
        // Her own switches are hers, not the wallpaper's.
        assert_eq!(run(&["--katze", "--beenden"]).unwrap().action, Action::Cat);
        assert_eq!(run(&["--katze", "--umschalten"]).unwrap().action, Action::Cat);
        assert_eq!(run(&["--befehl", "pause"]).unwrap().action, Action::Send("pause".into()));
        assert_eq!(run(&["--autostart"]).unwrap().action, Action::Autostart { cat: false, on: true });
        assert_eq!(run(&["--autostart-katze", "aus"]).unwrap().action, Action::Autostart { cat: true, on: false });
        let a = run(&["--background", "--stil", "99", "--szene", "leben", "--stunden", "1,5"]).unwrap();
        assert_eq!(a.options, Options { style: Some(STYLES.len() - 1), scene: Some("leben".into()), hours: Some(1.5), preroll: 0.0 });
    }

    #[test]
    fn a_file_becomes_the_wallpaper_and_the_unknown_is_refused() {
        let me = std::env::current_exe().unwrap();
        assert_eq!(run(&[me.to_str().unwrap()]).unwrap().action, Action::SetFile(me));
        assert!(run(&["--dance"]).is_err());
        assert!(run(&["/no/such/file.png"]).is_err());
        assert!(run(&["--stil"]).is_err());
        assert!(run(&["--stil", "x"]).is_err());
    }
}
