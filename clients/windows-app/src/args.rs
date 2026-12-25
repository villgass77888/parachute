//! The command line. No argument starts a task.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Into the tray, with the window open.
    Open,
    /// Into the tray only (at sign-in).
    Tray,
    Version,
}

pub fn parse(args: &[String]) -> Result<Start, String> {
    match args {
        [] => Ok(Start::Open),
        [one] => match one.as_str() {
            "--tray" => Ok(Start::Tray),
            "--version" => Ok(Start::Version),
            other => Err(format!("unknown argument {other:?}; use --tray or --version")),
        },
        _ => Err("one argument at most: --tray or --version".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_known_arguments_are_taken() {
        let p = |args: &[&str]| parse(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(p(&[]), Ok(Start::Open));
        assert_eq!(p(&["--tray"]), Ok(Start::Tray));
        assert_eq!(p(&["--version"]), Ok(Start::Version));
        for bad in [
            &["--text"][..],
            &["open notepad"],
            &["--tray", "--version"],
            &["--TRAY"],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }
}
