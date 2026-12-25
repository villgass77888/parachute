//! Starting Parachute when the user signs in, pure: the text Windows keeps
//! and what to do about it. `win::autostart` reads and writes it.

use std::path::Path;

/// Windows runs no longer line from the Run key.
const LONGEST: usize = 260;

/// The line that starts `program` in the tray. Quoted: a folder can have a
/// space in its name, and Windows would try the part before it first.
pub fn line(program: &Path) -> Result<String, String> {
    let path = program
        .to_str()
        .filter(|p| !p.contains('"') && program.is_absolute())
        .ok_or("the folder Parachute is in has a name Windows cannot start it from")?;
    let line = format!("\"{path}\" --tray");
    match line.encode_utf16().count() {
        n if n <= LONGEST => Ok(line),
        _ => Err("the folder Parachute is in has too long a name to start it at sign-in".into()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fix {
    Nothing,
    /// Parachute was moved or updated: keep this line instead.
    Write(String),
    /// Someone removed the line, so the setting is off too.
    TurnOff,
}

/// At the start of the app: the setting, what Windows has, and what it should.
pub fn at_start(on: bool, there: Option<&str>, line: &str) -> Fix {
    match there {
        _ if !on => Fix::Nothing,
        None => Fix::TurnOff,
        Some(there) if there == line => Fix::Nothing,
        Some(_) => Fix::Write(line.into()),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn the_line_is_the_quoted_path_and_the_tray_argument() {
        let line = |p: &str| line(Path::new(p));
        let at = r"C:\Program Files\Parachute\Parachute.exe";
        assert_eq!(line(at), Ok(format!("\"{at}\" --tray")));
        assert!(line("Parachute.exe").is_err(), "only a whole path");
        assert!(line("C:\\a\" b.exe").is_err());
        let long = format!(r"C:\{}\p.exe", "x".repeat(LONGEST));
        assert!(line(&long).unwrap_err().contains("too long"));
        // What follows the path is what the program itself takes.
        assert_eq!(crate::args::parse(&["--tray".into()]), Ok(crate::args::Start::Tray));
    }

    #[test]
    fn a_line_someone_removed_stays_away() {
        assert_eq!(at_start(true, Some("a"), "a"), Fix::Nothing);
        assert_eq!(at_start(true, Some("old"), "a"), Fix::Write("a".into()));
        assert_eq!(at_start(true, None, "a"), Fix::TurnOff);
        for there in [None, Some("a"), Some("someone else's")] {
            assert_eq!(at_start(false, there, "a"), Fix::Nothing, "off: never touched");
        }
    }
}
