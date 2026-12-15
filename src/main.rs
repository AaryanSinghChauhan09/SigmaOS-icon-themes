#![forbid(unsafe_code)]
//! SigmaOS-icon-themes CLI — freedesktop icon theme tool.
//!
//!   icons list                 Installed themes
//!   icons show THEME           Theme details (dirs, contexts, inherits)
//!   icons lookup THEME ICON [SIZE]   Resolve icon path
//!   icons dirs                  Search dirs
//!
//! Env: SIGMAOS_ICON_DIRS.

use std::process::ExitCode;

use icon_themes::{installed_themes, load_theme, lookup_icon, theme_dirs};

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-icon-themes: {msg}");
    ExitCode::FAILURE
}

const USAGE: &str = "usage: sigmaos-icon-themes <command>\n\
         \n\
         commands:\n\
         \x20 list\n\
         \x20 show THEME\n\
         \x20 lookup THEME ICON [SIZE]\n\
         \x20 dirs";

fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2);
}

fn help() -> ! {
    println!("{USAGE}");
    std::process::exit(0);
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        help();
    }
    match args[0].as_str() {
        "list" => {
            let themes = installed_themes();
            if themes.is_empty() {
                println!("no icon themes found");
                return ExitCode::from(1);
            }
            for t in themes {
                let detail = t
                    .index
                    .as_ref()
                    .map(|i| {
                        format!(
                            "{} dirs, inherits: {}",
                            i.directories.len(),
                            if i.inherits.is_empty() {
                                "-".into()
                            } else {
                                i.inherits.join(",")
                            }
                        )
                    })
                    .unwrap_or_else(|| "no index.theme".into());
                println!("{}\t{}", t.name, detail);
            }
            ExitCode::SUCCESS
        }
        "show" => {
            let Some(name) = args.get(1) else { usage() };
            match load_theme(name) {
                Ok(t) => {
                    println!("name: {}", t.name);
                    if let Some(c) = &t.comment {
                        println!("comment: {c}");
                    }
                    println!("hidden: {}", t.hidden);
                    println!(
                        "inherits: {}",
                        if t.inherits.is_empty() {
                            "-".into()
                        } else {
                            t.inherits.join(", ")
                        }
                    );
                    println!("directories: {}", t.directories.len());
                    for d in &t.directories {
                        println!(
                            "  {} size={} scale={} ctx={}",
                            d.name,
                            d.size,
                            d.scale,
                            d.context.as_deref().unwrap_or("-")
                        );
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "lookup" => {
            if args.len() < 3 {
                usage();
            }
            let size: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(48);
            match lookup_icon(&args[1], &args[2], size) {
                Some(p) => {
                    println!("{}", p.display());
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!("icon not found");
                    ExitCode::from(1)
                }
            }
        }
        "dirs" => {
            for d in theme_dirs() {
                println!("{}", d.display());
            }
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}
