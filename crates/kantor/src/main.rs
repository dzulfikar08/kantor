//! Kantor: one binary for Docs, Sheets, Slides, the PDF viewer and Notes.
//!
//! ```text
//! kantor                    open the Home screen
//! kantor FILE...            open each FILE in the app matching its extension,
//!                           in tabs of the open window (see handover.rs)
//! kantor --new-window ...   the same in a window of its own
//! kantor --sheets [FILE]    start Sheets (likewise --docs, --slides)
//! kantor mcp                MCP server on stdio for AI agents (see mcp/)
//! kantor pdf TOOL ...       PDF tools without a window (see cli/pdf.rs)
//! kantor convert IN OUT     convert without a window (see cli/convert.rs)
//! kantor slides build ...   build and edit .pptx from JSON (see cli/slides.rs)
//! kantor docs build ...     build, check and edit .docx from JSON (see cli/docs.rs)
//! ```
//!
//! On Windows a release kantor.exe is a GUI program (no console window pops up
//! when it starts), so in a terminal its output goes nowhere unless redirected.
//! Terminals run `kantor.com` instead (crates/kantor_console), which `cmd` and
//! PowerShell pick before kantor.exe for a bare `kantor`.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

extern crate gpui_kit as gpui;

mod actions;
mod agent;
mod ai;
mod cli;
mod compare;
mod handover;
mod harness;
mod ipc;
mod launch;
mod mcp;
mod open_files;
mod other_windows;
mod theme;
mod workspace;

use std::path::PathBuf;

use anyhow::{Result, bail};
use gpui_kit::*;
use workspace::{AppKind, MovedTab, Workspace};

struct Args {
    app: Option<AppKind>,
    /// Files to open, each in its own tab (`kantor a.xlsx b.docx`; the
    /// Linux launchers pass every selected file, `Exec=kantor %F`).
    files: Vec<PathBuf>,
    /// Not in tabs of a Kantor already open.
    new_window: bool,
    /// The tab another Kantor's user moved to a window of its own.
    moved: Option<MovedTab>,
}

const USAGE: &str = "usage: kantor [--docs | --sheets | --slides | --notes] [--new-window] [FILE...]\n\
    \x20      kantor mcp [--no-launch] [--print-config]\n\
    \x20      kantor pdf <tool> [options]\n\
    \x20      kantor convert [options] INPUT OUTPUT\n\
    \x20      kantor slides <build|list|edit|schema|merge> ...\n\
    \x20      kantor docs <build|list|check|edit|schema|merge> ...\n\
    \x20      kantor sheets <build|list|edit|check|schema> ...\n\
    \x20      kantor sheets merge TEMPLATE.xlsx DATA -o DIR [options]\n\
    \x20      kantor pls <run|check|schema> --model MODEL.json --data DATA ...\n\
    \x20      kantor stats <run|schema> --spec SPEC.json [--data DATA] ...\n\
    \x20      kantor stats import-survey ANSWERS.csv -o DATA.xlsx [--lang id|en]\n\
    \x20      kantor qual <new|import|code|list|segments|matrix|words|merge|agreement|export> PROJECT.kqual ...\n\
    \x20      kantor agent run --skill DIR --dir DIR --model ID --base-url URL PROMPT\n\
    \n\
    Kantor is a native office suite. With no arguments it opens the Home screen.\n\
    Files open in tabs of the Kantor window already open, if there is one;\n\
    --new-window opens them in a window of their own.\n\
    Docs opens .docx (and imports .rtf, .doc, .odt and .wpd), Sheets .xlsx/.csv/.ods,\n\
    Slides .pptx (and imports .ppt and .odp),\n\
    .pdf files open in the PDF viewer and .md notes in Notes (see plan.md).\n\
    `kantor mcp` lets AI agents edit the open documents (kantor mcp --help).\n\
    `kantor pdf` merges, splits, rotates, watermarks and numbers PDFs (kantor pdf --help).\n\
    `kantor convert` converts .docx to .pdf and between spreadsheet formats\n\
    without opening a window (kantor convert --help).\n\
    `kantor slides` builds and edits presentations from JSON (kantor slides --help).\n\
    `kantor docs` builds, checks and revises Word documents from JSON (kantor docs --help).\n\
    `kantor sheets` builds, edits, lists and checks workbooks from JSON (kantor sheets --help).\n\
    `kantor docs merge`, `kantor slides merge` and `kantor sheets merge` fill a template\n\
    in once per row of a workbook or CSV file (mail merge; add --help).\n\
    `kantor pls` runs PLS-SEM (as SmartPLS does) on survey data (kantor pls --help).\n\
    `kantor stats` runs SPSS-style statistics (validity, reliability, regression,\n\
    t-tests, ANOVA, chi-square, nonparametric tests, logistic regression, factor analysis,\n\
    PROCESS mediation and moderation) on survey data (kantor stats --help).\n\
    `kantor qual` codes interview and FGD transcripts and exports the codebook, matrices\n\
    and a thematic analysis report (kantor qual --help).\n\
    `kantor agent run` lets a model make decks, documents and workbooks in one folder\n\
    with these tools, following a skill (kantor agent --help).";

fn parse_args() -> Result<Args> {
    let mut app = None;
    let mut files = Vec::new();
    let mut new_window = false;
    let mut moved = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            Some("-V" | "--version") => {
                // `kantor 0.2.0`, nightlies `kantor 0.2.0 (nightly 2026-11-10 14:30)`.
                println!("kantor {}", kantor_update::current_build().display());
                std::process::exit(0);
            }
            Some("--docs") => app = Some(AppKind::Docs),
            Some("--sheets") => app = Some(AppKind::Sheets),
            Some("--slides") => app = Some(AppKind::Slides),
            Some("--notes") => app = Some(AppKind::Notes),
            Some("--qual") => app = Some(AppKind::Qual),
            Some("--new-window") => new_window = true,
            // Between two Kantors only, so not in the usage text.
            Some(workspace::MOVED_TAB) => {
                let json = args.next().unwrap_or_default();
                moved = Some(MovedTab::from_arg(&json)?);
                new_window = true;
            }
            Some(s) if s.starts_with('-') => bail!("unknown option {s}\n\n{USAGE}"),
            // A launcher that passes URLs (`%U`) sends file:// ones.
            Some(s) if s.contains("://") => match open_files::path_from_url(s) {
                Some(path) => files.push(path),
                None => bail!("{s} is not a file\n\n{USAGE}"),
            },
            _ => files.push(PathBuf::from(arg)),
        }
    }
    Ok(Args {
        app,
        files,
        new_window,
        moved,
    })
}

/// What the Mac App Store build says for the command-line file tools.
fn store_cli_refusal(cmd: &str) -> String {
    format!(
        "kantor {cmd}: not available in the Mac App Store version of Kantor.\n\
         macOS runs App Store apps in a sandbox that can only open files you choose in\n\
         Kantor's own windows, not files named on a command line. The download from\n\
         https://kantor.paparanai.id is the same app with the command-line tools.\n\
         (`kantor mcp` works here: agents can edit the documents open in Kantor.)"
    )
}

fn main() {
    if kantor_core::SANDBOXED
        && let Some(cmd) = std::env::args()
            .nth(1)
            .filter(|a| a != "mcp" && kantor_console::COMMANDS.contains(&a.as_str()))
    {
        eprintln!("{}", store_cli_refusal(&cmd));
        std::process::exit(2);
    }
    // A Publisher import lays text out as it reads, in the CLI too.
    slides_engine::smartart_fit::set_text_measure(slides_scene::text::text_extent);
    if std::env::args_os().nth(1).is_some_and(|a| a == "pdf") {
        std::process::exit(cli::pdf::main(std::env::args_os().skip(2).collect()));
    }
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.first().map(String::as_str) == Some("mcp") {
        // stdout carries the protocol; logs go to stderr.
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        std::process::exit(mcp::main(&raw[1..]));
    }
    if raw.first().map(String::as_str) == Some("slides") {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        std::process::exit(cli::slides::main(&args));
    }
    if raw.first().map(String::as_str) == Some("docs") {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        std::process::exit(cli::docs::main(&args));
    }
    if raw.first().map(String::as_str) == Some("sheets")
        && raw.get(1).map(String::as_str) != Some("merge")
    {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        std::process::exit(cli::sheets::main(&args));
    }
    if raw.first().map(String::as_str) == Some("sheets")
        && raw.get(1).map(String::as_str) == Some("merge")
    {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let app = cli::merge::App::Sheets;
        let args: Vec<_> = std::env::args_os().skip(3).collect();
        std::process::exit(cli::merge::main(app, &args));
    }
    if raw.first().map(String::as_str) == Some("pls") {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        std::process::exit(cli::pls::main(&args));
    }
    if raw.first().map(String::as_str) == Some("sem") {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        std::process::exit(cli::sem::main(&args));
    }
    if raw.first().map(String::as_str) == Some("history") {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        std::process::exit(cli::history::main(&args));
    }
    if raw.first().map(String::as_str) == Some("sharepoint") {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        std::process::exit(cli::sharepoint::main(&args));
    }
    if raw.first().map(String::as_str) == Some("diff") {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        std::process::exit(cli::diff::main(&args));
    }
    if raw.first().map(String::as_str) == Some("qual") {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        std::process::exit(cli::qual::main(&args));
    }
    if raw.first().map(String::as_str) == Some("stats") {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        std::process::exit(cli::stats::main(&args));
    }
    if raw.first().map(String::as_str) == Some("agent") {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        std::process::exit(cli::agent::main(&args));
    }
    if raw.first().map(String::as_str) == Some("convert") {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        std::process::exit(cli::convert::main(&args));
    }
    env_logger::Builder::from_env(
        env_logger::Env::default()
            .default_filter_or("warn,kantor=info,sheets_ui=info,docs_ui=info,slides_ui=info"),
    )
    .init();
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("kantor: {e:#}");
            std::process::exit(2);
        }
    };

    // Before GPUI starts: it takes the activation token out of the environment.
    let turn = match handover::start(args.app, &args.files, args.new_window) {
        handover::Start::HandedOver => return,
        handover::Start::Window(turn) => turn,
    };

    // Finder's Open With, double-clicks and Dock drops (macOS): queued until
    // the window can take them (see open_files).
    let open_requests = open_files::OpenRequests::default();
    let application = gpui_kit::application().with_assets(kantor_ui::KantorAssets);
    application.on_open_urls(open_requests.handler());
    application.run(move |cx| {
        gpui_kit::init(cx);
        kantor_ui::fonts::add_bundled(cx);
        kantor_ui::widget_strings::init();
        theme::init(cx);
        kantor_ui::perf::watch_main_thread(cx);
        kantor_ui::find_bar::init(cx);
        sheets_ui::init(cx);
        cx.set_global(sheets_ui::pls::PlsHooks {
            write: agent::pls::write_for_ui,
            summary: agent::pls::summary_text,
        });
        cx.set_global(sheets_ui::pls::SemHooks {
            write: agent::sem::write_for_ui,
            summary: agent::sem::summary_text,
        });
        cx.set_global(sheets_ui::stats::StatsHooks {
            write_docx: agent::stats::write_docx_for_ui,
            write_xlsx: agent::stats::write_xlsx_for_ui,
        });
        docs_ui::init(cx);
        slides_ui::init(cx);
        pdf_ui::init(cx);
        notes_ui::init(cx);
        qual_ui::init(cx);
        cx.set_global(qual_ui::QualHooks {
            write_docx: agent::qual::write_docx_for_ui,
            write_xlsx: agent::qual::write_xlsx_for_ui,
            read_grid: agent::qual::read_grid_for_ui,
        });

        ai::init(cx);
        workspace::init_cloud_panels(cx);
        actions::bind_keys(cx);

        let (window_bounds, display_id) = match &args.moved {
            Some(moved) => workspace::placement::opening_moved(moved.at, cx),
            None => workspace::placement::opening(cx),
        };
        let options = WindowOptions {
            app_id: Some("kantor".into()),
            titlebar: Some(TitlebarOptions {
                title: Some("Kantor".into()),
                ..Default::default()
            }),
            window_bounds: Some(window_bounds),
            display_id,
            window_min_size: Some(size(px(720.), px(480.))),
            ..Default::default()
        };

        let Args {
            app,
            mut files,
            moved,
            ..
        } = args;
        // A cold start by Open With: the files the system sent before
        // the window existed open in it (no Home screen first).
        files.extend(open_requests.take_pending());
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| Workspace::new(app, files, moved, window, cx))
        });
        let (window, workspace) = match opened {
            Ok(opened) => opened,
            Err(err) => {
                eprintln!("kantor: failed to open a window: {err:#}");
                std::process::exit(1);
            }
        };
        let _ = window.update(cx, |_, window, _| {
            workspace::placement::correct_size(window_bounds, window)
        });
        start_agent_endpoint(window, workspace.clone(), cx);
        // The next start can hand its files to this window now.
        drop(turn);
        open_later_requests(&open_requests, window, workspace.clone(), cx);
        // A downloaded update goes in place when Kantor quits. Cloud
        // locks are released by every way of quitting: the Quit command
        // and closing the window do it before this (then there's nothing
        // left here), the system's quit (macOS Dock or logout, Windows
        // shutdown or logout) gets here directly. This runs before
        // GPUI's short shutdown timeout starts.
        let updating = workspace.clone();
        cx.on_app_quit(move |cx| {
            updating.update(cx, |ws, _| {
                ws.apply_update_on_quit();
                ws.cloud_quit();
            });
            async {}
        })
        .detach();
        #[cfg(unix)]
        quit_on_signals(window, workspace.clone(), cx);
        // Ctrl+Q while focus is outside the workspace (a dialog): still
        // goes through the unsaved-changes check.
        cx.on_action(move |_: &actions::Quit, cx| {
            let workspace = workspace.clone();
            let _ = window.update(cx, |_, window, cx| {
                workspace.update(cx, |ws, cx| ws.request_quit(window, cx))
            });
        });
        cx.activate(true);
    });
}

/// SIGTERM (logout, shutdown, `kill`), SIGINT (Ctrl+C in a terminal) and
/// SIGHUP (the terminal closed) quit Kantor as the Quit command would,
/// minus the questions nobody is there to answer: unsaved documents keep
/// their recovery copies (offered at the next start), cloud documents keep
/// their working copies, and cloud locks are released. A second signal, or
/// [`SIGNAL_QUIT_LIMIT`] without having quit, ends the process at once.
#[cfg(unix)]
fn quit_on_signals(window: AnyWindowHandle, workspace: Entity<Workspace>, cx: &mut App) {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

    let mut signals = match signal_hook::iterator::Signals::new([SIGTERM, SIGINT, SIGHUP]) {
        Ok(s) => s,
        Err(e) => {
            log::warn!("can't handle quit signals: {e}");
            return;
        }
    };
    let (tx, rx) = async_channel::bounded::<i32>(1);
    let _ = std::thread::Builder::new()
        .name("kantor-signals".into())
        .spawn(move || {
            let mut first = true;
            for sig in signals.forever() {
                if !first {
                    std::process::exit(128 + sig);
                }
                first = false;
                log::info!("signal {sig}: quitting");
                let _ = tx.send_blocking(sig);
                std::thread::spawn(move || {
                    std::thread::sleep(SIGNAL_QUIT_LIMIT);
                    log::warn!(
                        "still running {} s after signal {sig}: exiting",
                        SIGNAL_QUIT_LIMIT.as_secs()
                    );
                    std::process::exit(128 + sig);
                });
            }
        });
    cx.spawn(async move |cx| {
        if rx.recv().await.is_ok() {
            let quit = window.update(cx, |_, _, cx| {
                workspace.update(cx, |ws, cx| ws.quit_unattended(cx))
            });
            if quit.is_err() {
                // The window is gone already: quit anyway (the app-quit hook
                // releases the locks).
                cx.update(|cx| cx.quit());
            }
        }
    })
    .detach();
}

/// How long quitting after a signal may take before the process just ends
/// (lock release waits at most a few seconds of it).
#[cfg(unix)]
const SIGNAL_QUIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Open the files the system sends once Kantor is running (Open With,
/// double-clicks and Dock drops on macOS), in the window's tabs.
fn open_later_requests(
    requests: &open_files::OpenRequests,
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
    cx: &mut App,
) {
    let rx = requests.receiver();
    cx.spawn(async move |cx| {
        while let Ok(paths) = rx.recv().await {
            let _ = window.update(cx, |_, window, cx| {
                window.activate_window();
                workspace.update(cx, |ws, cx| ws.open_paths(None, paths, window, cx))
            });
        }
    })
    .detach();
}

/// Listen for `kantor mcp` (see [`ipc`]) and run its tool calls on the main
/// thread against `workspace`. The socket is removed when Kantor quits.
fn start_agent_endpoint(window: AnyWindowHandle, workspace: Entity<Workspace>, cx: &mut App) {
    use futures::StreamExt as _;

    let Some(dir) = ipc::socket_dir() else {
        log::warn!("MCP endpoint off: HOME is not set");
        return;
    };
    let (server, mut requests) = match ipc::serve(&dir) {
        Ok(s) => s,
        Err(err) => {
            log::warn!("MCP endpoint off: can't listen in {}: {err}", dir.display());
            return;
        }
    };
    log::info!("MCP endpoint at {}", server.path.display());
    // Files opened from now on go to the window used last.
    let used = server.used.clone();
    let _ = window.update(cx, |_, window, cx| {
        workspace.update(cx, |_, cx| {
            cx.observe_window_activation(window, move |_, _, _| used.now())
                .detach()
        })
    });
    cx.spawn(async move |cx| {
        while let Some(req) = requests.next().await {
            if req.tool == handover::OPEN_FILES {
                let _ = window.update(cx, |_, window, cx| {
                    handover::accept(req, &workspace, window, cx)
                });
                continue;
            }
            let (tool, args) = (req.tool.clone(), req.args.clone());
            let result = window
                .update(cx, |_, window, cx| {
                    workspace.update(cx, |ws, cx| ws.agent_call(&tool, args, window, cx))
                })
                .unwrap_or_else(|_| Err("Kantor's window is closed".into()));
            req.respond(result);
        }
    })
    .detach();
    cx.on_app_quit(move |_| {
        server.remove();
        async {}
    })
    .detach();
}

#[cfg(test)]
mod tests {
    /// Only the workspace names the window: it knows which document is in
    /// front. A document that finished opening behind another tab used to
    /// put its own name there (`kantor a.xlsx b.docx c.pptx` showed the
    /// presentation under "a.xlsx").
    #[std::prelude::v1::test]
    fn documents_leave_the_window_title_alone() {
        fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    rust_files(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        for entry in std::fs::read_dir(crates).unwrap().flatten() {
            if entry.file_name().to_string_lossy().ends_with("_ui") {
                rust_files(&entry.path().join("src"), &mut files);
            }
        }
        assert!(files.len() > 50, "found {}", files.len());
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            assert!(!text.contains("set_window_title"), "{}", file.display());
        }
    }

    /// Every subcommand `main` dispatches is in `kantor_console::COMMANDS`,
    /// so `kantor.com` on Windows waits for it instead of opening the app
    /// detached (which dropped `docs` and `slides` until 0.40.1).
    #[std::prelude::v1::test]
    fn every_subcommand_is_known_to_kantor_com() {
        let src = include_str!("main.rs");
        let body = &src[src.find("\nfn main() {").expect("fn main")..];
        let body = &body[..body
            .find("let args = match parse_args()")
            .expect("parse_args")];
        let mut found = Vec::new();
        for pat in [
            "raw.first().map(String::as_str) == Some(\"",
            "is_some_and(|a| a == \"",
        ] {
            for (i, _) in body.match_indices(pat) {
                let rest = &body[i + pat.len()..];
                found.push(&rest[..rest.find('"').expect("closing quote")]);
            }
        }
        assert!(found.len() >= 13, "parsed {found:?}");
        for cmd in found {
            assert!(
                kantor_console::COMMANDS.contains(&cmd),
                "`kantor {cmd}` is missing from kantor_console::COMMANDS"
            );
        }
    }
}
