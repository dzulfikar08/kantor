//! The command-line subcommands of `kantor`, shared by the main binary and
//! `kantor.com` (the Windows console front, see `main.rs`), so a new
//! subcommand can't be left out of one of them.

/// First arguments that make `kantor` a command-line tool rather than the
/// app. `crates/kantor/src/main.rs` dispatches each of these; a test there
/// checks that every subcommand it dispatches is listed here.
pub const COMMANDS: &[&str] = &[
    "convert",
    "pdf",
    "mcp",
    "docs",
    "slides",
    "sheets",
    "pls",
    "sem",
    "stats",
    "qual",
    "history",
    "diff",
    "agent",
    "sharepoint",
];

/// Whether `first` (the first argument) runs a command-line tool, which
/// `kantor.com` waits for, instead of opening the app.
pub fn is_cli(first: Option<&str>) -> bool {
    first
        .is_some_and(|a| COMMANDS.contains(&a) || matches!(a, "-V" | "--version" | "-h" | "--help"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_subcommands() {
        for a in [
            "convert",
            "pdf",
            "mcp",
            "docs",
            "slides",
            "sheets",
            "qual",
            "stats",
            "pls",
            "sem",
            "history",
            "diff",
            "sharepoint",
            "agent",
            "--version",
            "-V",
            "--help",
            "-h",
        ] {
            assert!(is_cli(Some(a)), "{a}");
        }
        for a in ["report.xlsx", "--sheets", "--docs", "--slides", "docs.docx"] {
            assert!(!is_cli(Some(a)), "{a}");
        }
        assert!(!is_cli(None));
    }
}
