use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{bail, Result};
use clap::Parser;
use rsdocs::shell_index;

/// Generate a first-level redirect `index.html` for a documentation folder.
#[derive(Debug, Parser)]
#[command(
    name = "shell_index",
    version,
    about = "Generate a first-level redirect index.html for a documentation folder"
)]
struct Args {
    /// Target folder or relative HTML path, e.g. `clap` or `./clap/index.html`.
    target: String,

    /// Documentation root directory.
    #[arg(long, default_value = ".")]
    root: PathBuf,

    /// Page title. Defaults to the target index's <title>, or "<dir> docs".
    #[arg(long)]
    title: Option<String>,

    /// Output file. Defaults to `<root>/index.html`, or `<root>/(shell)index.html`
    /// when an index.html already exists.
    #[arg(long)]
    output: Option<PathBuf>,

    /// Link text in the body. Defaults to the title.
    #[arg(long)]
    text: Option<String>,

    /// HTML lang attribute.
    #[arg(long, default_value = "en")]
    lang: String,

    /// Overwrite an explicitly specified --output file.
    #[arg(long)]
    force: bool,
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("error: {error:#}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<()> {
    let args = Args::parse();

    if !args.root.is_dir() {
        bail!("root {} is not a directory", args.root.display());
    }

    let target = shell_index::normalize_target(&args.target)?;
    let target_is_local = target.starts_with("./") || target.starts_with("../");
    let target_relative = target.trim_start_matches("./");
    let target_file = if target_is_local {
        Some(args.root.join(target_relative))
    } else {
        None
    };

    let title = match args.title {
        Some(title) => title,
        None => {
            let from_index = target_file
                .as_deref()
                .filter(|path| path.is_file())
                .and_then(shell_index::derive_title_from_index);
            from_index.unwrap_or_else(|| {
                let folder = target_relative
                    .trim_end_matches("/index.html")
                    .rsplit('/')
                    .next()
                    .unwrap_or("docs");
                format!("{folder} docs")
            })
        }
    };

    let text = args.text.unwrap_or_else(|| title.clone());

    if let Some(path) = target_file.as_deref() {
        if !path.exists() {
            eprintln!(
                "warning: target {} does not exist yet; the redirect will work once it is created",
                path.display()
            );
        }
    }

    match args.output {
        Some(output) => {
            if output.exists() && !args.force {
                bail!(
                    "{} already exists; pass --force to overwrite it",
                    output.display()
                );
            }
            shell_index::write_page(&output, &target, &title, Some(&text), &args.lang)?;
            println!("wrote {}", output.display());
        }
        None => {
            let (path, used_fallback) = shell_index::default_output_path(&args.root);
            shell_index::write_page(&path, &target, &title, Some(&text), &args.lang)?;
            if used_fallback {
                eprintln!(
                    "warning: {} already exists and was left untouched; shell written to {}",
                    args.root.join("index.html").display(),
                    path.display()
                );
            }
            println!("wrote {}", path.display());
        }
    }

    Ok(())
}
