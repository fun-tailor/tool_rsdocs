use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};

use rsdocs::{cargo_doc, naming, shell_index, staging, toolchain};

#[derive(Debug, Parser)]
#[command(
    name = "rsdocs",
    version,
    about = "Package Rust std and single-crate rustdoc output into documentation libraries"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Package the std documentation of a rustup toolchain.
    Std(StdArgs),
    /// Run `cargo doc` for one crate and package the result.
    Crate(CrateArgs),
    /// List discovered rustup toolchains.
    List(ListArgs),
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum SuffixMode {
    /// Add the toolchain suffix only when multiple toolchains provide docs.
    Auto,
    /// Always add the toolchain suffix.
    Always,
    /// Never add the toolchain suffix.
    Never,
}

#[derive(Debug, Parser)]
struct StdArgs {
    /// Toolchain directory name, e.g. `stable-x86_64-pc-windows-msvc`.
    #[arg(long)]
    toolchain: Option<String>,

    /// rustup home; defaults to `RUSTUP_HOME`, then `~/.rustup`.
    #[arg(long)]
    rustup_home: Option<PathBuf>,

    /// Use this `.../share/doc/rust/html` directory directly instead of
    /// discovering a rustup toolchain.
    #[arg(long)]
    html_dir: Option<PathBuf>,

    /// Override the Rust version used in the package name.
    #[arg(long)]
    version: Option<String>,

    /// When to append the toolchain name to the package name.
    #[arg(long, value_enum, default_value = "auto")]
    suffix: SuffixMode,

    /// Output directory (default: current directory).
    #[arg(long, default_value = ".")]
    out: PathBuf,

    /// Output a folder instead of a zip.
    #[arg(long)]
    no_zip: bool,

    /// Do not set the UTF-8 name flag on zip entries.
    #[arg(long)]
    no_utf8_flag: bool,

    /// Also copy `src/` and `src-files*.js` so Source links work.
    #[arg(long)]
    with_src: bool,

    /// Also copy the other crates listed in `crates*.js` (core, alloc, …).
    #[arg(long)]
    with_deps: bool,

    /// Override the shell page title.
    #[arg(long)]
    title: Option<String>,

    /// Replace an existing output.
    #[arg(long)]
    force: bool,

    /// With zip output, keep the uncompressed package directory too.
    #[arg(long)]
    keep: bool,

    /// Print what would be copied without writing anything.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Parser)]
struct CrateArgs {
    /// Package to document.
    #[arg(short = 'p', long)]
    package: Option<String>,

    /// Path to Cargo.toml (or a directory containing it).
    #[arg(long)]
    manifest_path: Option<PathBuf>,

    /// Package an existing rustdoc output root instead of running `cargo doc`.
    #[arg(long)]
    doc_dir: Option<PathBuf>,

    /// Override the package name used in the output package.
    #[arg(long)]
    name: Option<String>,

    /// Override the version used in the output package.
    #[arg(long)]
    version: Option<String>,

    /// Override the rustdoc crate directory name (the directory containing index.html).
    #[arg(long)]
    doc_crate: Option<String>,

    /// Include dependency documentation (default is `--no-deps`).
    #[arg(long)]
    deps: bool,

    /// Parent directory for the temporary project used when the crate is not
    /// part of the current workspace. Must be an ASCII-only path.
    /// Defaults to the system temp directory.
    #[arg(long)]
    temp_dir: Option<PathBuf>,

    /// Version requirement for the temporary project dependency (default `*`).
    #[arg(long)]
    crate_version: Option<String>,

    /// Use a local path dependency instead of crates.io in the temporary project.
    #[arg(long)]
    crate_path: Option<PathBuf>,

    /// Keep the generated temporary project for inspection.
    #[arg(long)]
    keep_temp: bool,

    /// Output directory (default: current directory).
    #[arg(long, default_value = ".")]
    out: PathBuf,

    /// Output a folder instead of a zip.
    #[arg(long)]
    no_zip: bool,

    /// Do not set the UTF-8 name flag on zip entries.
    #[arg(long)]
    no_utf8_flag: bool,

    /// Skip `src/` and `src-files*.js`.
    #[arg(long)]
    no_src: bool,

    /// Override the shell page title.
    #[arg(long)]
    title: Option<String>,

    /// Replace an existing output.
    #[arg(long)]
    force: bool,

    /// With zip output, keep the uncompressed package directory too.
    #[arg(long)]
    keep: bool,

    /// Print what would be copied without writing anything.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Parser)]
struct ListArgs {
    /// rustup home; defaults to `RUSTUP_HOME`, then `~/.rustup`.
    #[arg(long)]
    rustup_home: Option<PathBuf>,
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("错误: {error:#}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Std(args) => cmd_std(args),
        Command::Crate(args) => cmd_crate(args),
        Command::List(args) => cmd_list(args),
    }
}

struct StdSource {
    html_dir: PathBuf,
    toolchain_name: Option<String>,
    version: Option<String>,
    docs_toolchain_count: usize,
}

fn resolve_std_source(args: &StdArgs) -> Result<StdSource> {
    if let Some(html_dir) = &args.html_dir {
        if !html_dir.join("std").join("index.html").is_file() {
            bail!(
                "{} does not look like a rustdoc html directory (missing std/index.html)",
                html_dir.display()
            );
        }
        return Ok(StdSource {
            html_dir: html_dir.clone(),
            toolchain_name: toolchain_name_from_html_dir(html_dir),
            version: args
                .version
                .clone()
                .or_else(|| read_version_from_html(html_dir)),
            docs_toolchain_count: 1,
        });
    }

    let home = toolchain::rustup_home(args.rustup_home.as_deref())?;
    let toolchains = toolchain::discover(&home)?;
    let selected = toolchain::select(
        &toolchains,
        args.toolchain.as_deref(),
        toolchain::stdin_is_terminal(),
    )?;
    let docs_toolchain_count = toolchains.iter().filter(|item| item.has_docs).count();

    Ok(StdSource {
        html_dir: selected.html_dir,
        toolchain_name: Some(selected.name),
        version: args.version.clone().or(selected.version),
        docs_toolchain_count,
    })
}

fn cmd_std(args: StdArgs) -> Result<()> {
    let source = resolve_std_source(&args)?;

    let version = match source.version {
        Some(version) => version,
        None => {
            eprintln!(
                "warning: could not determine the Rust version; using 'unknown' (pass --version to override)"
            );
            "unknown".to_string()
        }
    };

    let suffix = match args.suffix {
        SuffixMode::Never => None,
        SuffixMode::Always => source
            .toolchain_name
            .clone()
            .or_else(|| toolchain_name_from_html_dir(&source.html_dir)),
        SuffixMode::Auto => {
            if source.docs_toolchain_count > 1 {
                source
                    .toolchain_name
                    .clone()
                    .or_else(|| toolchain_name_from_html_dir(&source.html_dir))
            } else {
                None
            }
        }
    };

    let package_name = naming::std_package_name(&version, suffix.as_deref());
    let title = args
        .title
        .clone()
        .unwrap_or_else(|| format!("Rust {version} std docs"));

    let html_dir = &source.html_dir;
    let std_src = html_dir.join("std");
    if !std_src.join("index.html").is_file() {
        bail!("{} is missing std/index.html", html_dir.display());
    }

    if args.dry_run {
        println!("工具链: {}", source.toolchain_name.as_deref().unwrap_or("(html-dir)"));
        println!("源目录: {}", html_dir.display());
        println!("版本: {version}");
        println!("包名: {package_name}");
        println!("输出: {}{}", args.out.display(), std::path::MAIN_SEPARATOR);
        println!(
            "内容: std, static.files, search.index, crates*.js, trait.impl/type.impl（存在时）, help.html/settings.html"
        );
        if args.with_src {
            println!("额外: src/, src-files*.js");
        }
        if args.with_deps {
            println!("额外: crates*.js 中列出的其它 crate");
        }
        println!(
            "格式: {}",
            if args.no_zip { "未压缩目录" } else { "zip" }
        );
        return Ok(());
    }

    let options = staging::PublishOptions {
        out_dir: args.out.clone(),
        package_name: package_name.clone(),
        zip: !args.no_zip,
        force: args.force,
        keep: args.keep,
        utf8_names: !args.no_utf8_flag,
    };

    let title_for_stage = title.clone();
    let with_src = args.with_src;
    let with_deps = args.with_deps;

    let result = staging::stage_and_publish(&options, |root| {
        let mut stats = staging::CopyStats::default();

        println!("复制 std/ ...");
        stats.add(staging::copy_dir(&std_src, &root.join("std"))?);

        for (name, required) in [
            ("static.files", true),
            ("search.index", true),
            ("trait.impl", false),
            ("type.impl", false),
        ] {
            let src = html_dir.join(name);
            if src.is_dir() {
                println!("复制 {name}/ ...");
                stats.add(staging::copy_dir(&src, &root.join(name))?);
            } else if required {
                bail!("{} is missing {}", name, html_dir.display());
            }
        }

        for name in ["help.html", "settings.html"] {
            let src = html_dir.join(name);
            if src.is_file() {
                stats.add(staging::copy_file(&src, &root.join(name))?);
            } else {
                eprintln!("warning: {} is missing", src.display());
            }
        }

        let crates = staging::copy_matching_top_level(html_dir, root, |name| {
            name.starts_with("crates") && name.ends_with(".js")
        })?;
        if crates.is_empty() {
            bail!("no crates*.js found in {}", html_dir.display());
        }

        if with_src {
            let src = html_dir.join("src");
            if src.is_dir() {
                println!("复制 src/ ...");
                stats.add(staging::copy_dir(&src, &root.join("src"))?);
            } else {
                eprintln!("warning: src/ is missing; Source links will not work");
            }
            let src_files = staging::copy_matching_top_level(html_dir, root, |name| {
                name.starts_with("src-files") && name.ends_with(".js")
            })?;
            if src_files.is_empty() {
                eprintln!("warning: no src-files*.js found");
            }
        }

        if with_deps {
            let crate_names = parse_all_crates(html_dir, &crates)?;
            for name in crate_names {
                if name == "std" {
                    continue;
                }
                let src = html_dir.join(&name);
                if src.is_dir() {
                    println!("复制 {name}/ ...");
                    stats.add(staging::copy_dir(&src, &root.join(&name))?);
                } else {
                    eprintln!(
                        "warning: crate '{}' is listed in crates*.js but missing from {}",
                        name,
                        html_dir.display()
                    );
                }
            }
        }

        let (path, fallback) =
            shell_index::write_package_shell(root, "./std/index.html", &title_for_stage, None, "en")?;
        stats.files += 1;
        stats.bytes += fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        if fallback {
            eprintln!(
                "warning: {} already exists in the result; shell written to {}",
                root.join("index.html").display(),
                path.display()
            );
        }

        Ok(stats)
    })?;

    print_result(&result);
    Ok(())
}

fn cmd_crate(args: CrateArgs) -> Result<()> {
    let manifest_path = normalize_manifest_path(args.manifest_path.clone());
    let prepared = prepare_crate_source(&args, manifest_path.as_deref())?;

    let package_name = naming::crate_package_name(&prepared.package, &prepared.version);
    let title = args
        .title
        .clone()
        .unwrap_or_else(|| format!("{} docs", prepared.package));

    if args.dry_run {
        println!("包: {} {}", prepared.package, prepared.version);
        println!("rustdoc 目录: {}", prepared.doc_dir.display());
        println!("crate 目录: {}", prepared.doc_crate);
        println!("包名: {package_name}");
        println!("输出: {}{}", args.out.display(), std::path::MAIN_SEPARATOR);
        println!(
            "内容: {}",
            if args.no_src { "不含 src/" } else { "含 src/" }
        );
        println!(
            "格式: {}",
            if args.no_zip { "未压缩目录" } else { "zip" }
        );
        finish_temp_project(prepared.temp_project, args.keep_temp);
        return Ok(());
    }

    let options = staging::PublishOptions {
        out_dir: args.out.clone(),
        package_name: package_name.clone(),
        zip: !args.no_zip,
        force: args.force,
        keep: args.keep,
        utf8_names: !args.no_utf8_flag,
    };

    let no_src = args.no_src;
    let title_for_stage = title.clone();
    let doc_crate_for_stage = prepared.doc_crate.clone();
    let only_crate = prepared.only_crate.clone();
    let crate_dirs = if only_crate.is_some() {
        cargo_doc::find_doc_crates(&prepared.doc_dir).unwrap_or_default()
    } else {
        Vec::new()
    };
    let doc_dir = prepared.doc_dir.clone();

    let result = staging::stage_and_publish(&options, |root| {
        let mut stats = staging::CopyStats::default();
        println!(
            "复制文档（{}）...",
            if no_src { "跳过 src/" } else { "含 src/" }
        );
        stats.add(staging::copy_dir_with(&doc_dir, root, |relative| {
            if no_src && is_src_relative(relative) {
                return true;
            }
            if let Some(only) = &only_crate {
                if let Some(Component::Normal(first)) = relative.components().next() {
                    let first = first.to_string_lossy();
                    if first != only.as_str()
                        && crate_dirs.iter().any(|name| name == first.as_ref())
                    {
                        return true;
                    }
                }
            }
            false
        })?);

        let target = format!("./{doc_crate_for_stage}/index.html");
        let (path, fallback) =
            shell_index::write_package_shell(root, &target, &title_for_stage, None, "en")?;
        stats.files += 1;
        stats.bytes += fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        if fallback {
            eprintln!(
                "warning: {} already exists in the result; shell written to {}",
                root.join("index.html").display(),
                path.display()
            );
        }

        Ok(stats)
    })?;

    print_result(&result);
    finish_temp_project(prepared.temp_project, args.keep_temp);
    Ok(())
}

/// Everything needed to package one crate's documentation.
struct PreparedCrate {
    package: String,
    version: String,
    doc_crate: String,
    doc_dir: PathBuf,
    /// When documenting a dependency, only this crate directory is copied from
    /// `target/doc`; other crates may be stale output from earlier builds.
    only_crate: Option<String>,
    /// Temporary project created for crates outside the workspace.
    temp_project: Option<tempfile::TempDir>,
}

fn prepare_crate_source(args: &CrateArgs, manifest_path: Option<&Path>) -> Result<PreparedCrate> {
    if let Some(doc_dir) = &args.doc_dir {
        // Only consult Cargo when the user pointed at a manifest or package.
        // Otherwise the current directory could belong to an unrelated project
        // and would provide the wrong package name or crate directory.
        let metadata_info = if args.package.is_some() || manifest_path.is_some() {
            cargo_doc::resolve(manifest_path, args.package.as_deref()).ok()
        } else {
            None
        };

        let (package, version, doc_crate) = match metadata_info {
            Some(info) => (
                args.name.clone().unwrap_or(info.package_name),
                args.version.clone().unwrap_or(info.version),
                args.doc_crate.clone().unwrap_or(info.doc_crate_name),
            ),
            None => {
                let doc_crate = match args.doc_crate.clone() {
                    Some(name) => name,
                    None => {
                        let crates = cargo_doc::find_doc_crates(doc_dir)?;
                        match crates.as_slice() {
                            [only] => only.clone(),
                            [] => bail!(
                                "no crate documentation found in {}; pass --doc-crate",
                                doc_dir.display()
                            ),
                            _ => bail!(
                                "multiple crates found in {}: {}; pass --doc-crate",
                                doc_dir.display(),
                                crates.join(", ")
                            ),
                        }
                    }
                };
                let package = args.name.clone().unwrap_or_else(|| doc_crate.clone());
                let version = args.version.clone().unwrap_or_else(|| {
                    eprintln!(
                        "warning: version not specified for --doc-dir; using 'unknown' (pass --version)"
                    );
                    "unknown".to_string()
                });
                (package, version, doc_crate)
            }
        };

        ensure_doc_crate(doc_dir, &doc_crate)?;
        return Ok(PreparedCrate {
            package,
            version,
            doc_crate,
            doc_dir: doc_dir.clone(),
            only_crate: None,
            temp_project: None,
        });
    }

    let explicit_manifest = args.manifest_path.is_some();
    let workspace = match cargo_doc::metadata(manifest_path) {
        Ok(metadata) => Some(metadata),
        Err(error) => {
            if explicit_manifest {
                return Err(error);
            }
            None
        }
    };

    if let Some(metadata) = workspace.as_ref() {
        match args.package.as_deref() {
            Some(requested) => {
                if let Some(package) = cargo_doc::find_package(metadata, requested) {
                    return build_workspace_crate(args, manifest_path, metadata, package, false);
                }
            }
            None => {
                let package = cargo_doc::package_from_metadata(metadata, None)?;
                return build_workspace_crate(args, manifest_path, metadata, package, false);
            }
        }

        // `-p` names a dependency instead of a workspace member.
        if let Some(requested) = args.package.as_deref() {
            if let Ok(full) = cargo_doc::metadata_with_deps(manifest_path) {
                if let Some(package) = cargo_doc::find_package(&full, requested) {
                    return build_workspace_crate(args, manifest_path, &full, package, true);
                }
            }
            eprintln!(
                "warning: package '{}' is not a workspace member or dependency here; creating a temporary project",
                requested
            );
        }
    }

    let requested = match args.package.as_deref() {
        Some(name) => name,
        None => bail!(
            "当前目录不是 Cargo 项目，无法确定要生成哪个 crate 的文档。\n请用 -p/--package 指定 crate，例如：rsdocs crate -p anyhow"
        ),
    };

    let (temp_project, temp_manifest) = create_temp_project(requested, args)?;
    println!("临时项目: {}", temp_project.path().display());
    cargo_doc::run_cargo_doc(Some(&temp_manifest), Some(requested), true)?;

    let full = cargo_doc::metadata_with_deps(Some(&temp_manifest))?;
    let package = cargo_doc::find_package(&full, requested).with_context(|| {
        format!(
            "temporary project was built, but crate '{}' is missing from its metadata",
            requested
        )
    })?;
    let info = cargo_doc::info_for(&full, package);

    let (package, version, doc_crate) = apply_overrides(args, &info);
    ensure_doc_crate(&info.doc_dir, &doc_crate)?;
    Ok(PreparedCrate {
        package,
        version,
        doc_crate: doc_crate.clone(),
        doc_dir: info.doc_dir,
        only_crate: Some(doc_crate),
        temp_project: Some(temp_project),
    })
}

fn build_workspace_crate(
    args: &CrateArgs,
    manifest_path: Option<&Path>,
    metadata: &cargo_metadata::Metadata,
    package: &cargo_metadata::Package,
    dependency: bool,
) -> Result<PreparedCrate> {
    let info = cargo_doc::info_for(metadata, package);
    let requested = package.name.clone();

    if !dependency {
        println!("cargo doc: {requested}");
    } else {
        println!("cargo doc（依赖 crate）: {requested}");
    }
    cargo_doc::run_cargo_doc(
        manifest_path,
        Some(&requested),
        dependency || !args.deps,
    )?;

    let (package, version, doc_crate) = apply_overrides(args, &info);
    ensure_doc_crate(&info.doc_dir, &doc_crate)?;
    Ok(PreparedCrate {
        package,
        version,
        doc_crate: doc_crate.clone(),
        doc_dir: info.doc_dir,
        only_crate: dependency.then_some(doc_crate),
        temp_project: None,
    })
}

fn apply_overrides(args: &CrateArgs, info: &cargo_doc::CrateInfo) -> (String, String, String) {
    (
        args.name.clone().unwrap_or_else(|| info.package_name.clone()),
        args.version.clone().unwrap_or_else(|| info.version.clone()),
        args.doc_crate.clone().unwrap_or_else(|| info.doc_crate_name.clone()),
    )
}

fn create_temp_project(
    requested: &str,
    args: &CrateArgs,
) -> Result<(tempfile::TempDir, PathBuf)> {
    if !requested
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        bail!(
            "crate 名 '{}' 含有非法字符，无法生成临时项目",
            requested
        );
    }

    let parent = resolve_temp_parent(args.temp_dir.as_deref())?;
    fs::create_dir_all(&parent)
        .with_context(|| format!("creating temporary directory {}", parent.display()))?;

    let prefix = format!("rsdocs-{}-", naming::sanitize_component(requested));
    let temp_project = tempfile::Builder::new()
        .prefix(&prefix)
        .tempdir_in(&parent)
        .with_context(|| {
            format!(
                "creating a temporary project in {}",
                parent.display()
            )
        })?;

    let root = temp_project.path();
    let manifest = root.join("Cargo.toml");

    let dependency = if let Some(path) = &args.crate_path {
        let absolute = std::path::absolute(path).unwrap_or_else(|_| path.clone());
        format!(
            "{{ path = \"{}\" }}",
            toml_escape(&absolute.display().to_string())
        )
    } else {
        format!(
            "{{ version = \"{}\" }}",
            toml_escape(args.crate_version.as_deref().unwrap_or("*"))
        )
    };

    let manifest_text = format!(
        "[package]\n\
         name = \"rsdocs-temp\"\n\
         version = \"0.0.0\"\n\
         edition = \"2021\"\n\
         \n\
         [lib]\n\
         name = \"rsdocs_temp\"\n\
         path = \"src/lib.rs\"\n\
         \n\
         [dependencies]\n\
         {requested} = {dependency}\n"
    );
    fs::write(&manifest, manifest_text)
        .with_context(|| format!("writing {}", manifest.display()))?;

    let src = root.join("src");
    fs::create_dir_all(&src).with_context(|| format!("creating {}", src.display()))?;
    fs::write(src.join("lib.rs"), "")
        .with_context(|| format!("writing {}", src.join("lib.rs").display()))?;

    Ok((temp_project, manifest))
}

/// Resolve the directory that holds the generated temporary project.
fn resolve_temp_parent(explicit: Option<&Path>) -> Result<PathBuf> {
    let default = std::env::temp_dir();

    let chosen = if let Some(path) = explicit {
        path.to_path_buf()
    } else if toolchain::stdin_is_terminal() {
        println!("当前目录不是 Cargo 项目，或指定的 crate 不在当前项目/依赖中。");
        println!("将创建一个临时项目来生成文档，打包完成后自动删除。");
        println!("请输入临时目录（必须是不含中文的 ASCII 路径，留空使用默认值）：");
        println!("  默认: {}", default.display());
        print!("> ");
        std::io::stdout().flush().ok();

        let mut line = String::new();
        if std::io::stdin().read_line(&mut line)? == 0 {
            bail!("没有读取到输入；请用 --temp-dir 指定临时目录");
        }
        let line = line.trim();
        if line.is_empty() {
            default.clone()
        } else {
            PathBuf::from(line)
        }
    } else {
        default.clone()
    };

    let absolute = std::path::absolute(&chosen)
        .with_context(|| format!("resolving {}", chosen.display()))?;
    validate_temp_path(&absolute)?;
    Ok(absolute)
}

/// Temporary projects must live on an ASCII-only path: Cargo and some toolchains
/// still misbehave when the build directory contains non-ASCII characters.
fn validate_temp_path(path: &Path) -> Result<()> {
    let display = path.display().to_string();
    if !display.is_ascii() {
        bail!(
            "临时路径必须只包含 ASCII 字符（中文/非 ASCII 路径可能导致 Cargo 出错）：{display}\n\
             请用 --temp-dir 指定一个纯英文路径。"
        );
    }
    for component in path.components() {
        if let Component::Normal(name) = component {
            let name = name.to_string_lossy();
            if name
                .chars()
                .any(|ch| ch.is_control() || matches!(ch, '<' | '>' | '"' | '|' | '?' | '*'))
            {
                bail!("临时路径包含 Windows 不允许的字符：{display}");
            }
            if name.ends_with(' ') || name.ends_with('.') {
                bail!("临时路径中的目录名不能以空格或点结尾：{display}");
            }
        }
    }
    Ok(())
}

fn toml_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn finish_temp_project(temp_project: Option<tempfile::TempDir>, keep: bool) {
    if let Some(temp_project) = temp_project {
        if keep {
            let path = temp_project.keep();
            println!("临时项目已保留: {}", path.display());
        }
    }
}

fn ensure_doc_crate(doc_dir: &Path, doc_crate: &str) -> Result<()> {
    let index = doc_dir.join(doc_crate).join("index.html");
    if index.is_file() {
        return Ok(());
    }
    let available = cargo_doc::find_doc_crates(doc_dir).unwrap_or_default();
    bail!(
        "{} does not contain {}/index.html; available crates: {}",
        doc_dir.display(),
        doc_crate,
        if available.is_empty() {
            "(none)".to_string()
        } else {
            available.join(", ")
        }
    );
}

fn cmd_list(args: ListArgs) -> Result<()> {
    let home = toolchain::rustup_home(args.rustup_home.as_deref())?;
    let toolchains = toolchain::discover(&home)?;
    println!("rustup home: {}", home.display());
    if toolchains.is_empty() {
        println!("(no toolchains)");
        return Ok(());
    }
    for item in &toolchains {
        let docs = if item.has_docs { "docs" } else { "no rust-docs" };
        let default = if item.is_default { " [default]" } else { "" };
        println!(
            "  {:<45} {:<18} {}{}",
            item.name,
            item.version.as_deref().unwrap_or("unknown"),
            docs,
            default
        );
    }
    Ok(())
}

fn read_version_from_html(html_dir: &Path) -> Option<String> {
    let html = fs::read_to_string(html_dir.join("version_info.html")).ok()?;
    naming::extract_rust_version(&html)
}

fn toolchain_name_from_html_dir(html_dir: &Path) -> Option<String> {
    let components: Vec<_> = html_dir.components().collect();
    let index = components
        .iter()
        .position(|component| component.as_os_str() == "toolchains")?;
    components
        .get(index + 1)
        .map(|component| component.as_os_str().to_string_lossy().to_string())
}

fn parse_all_crates(html_dir: &Path, crates_files: &[String]) -> Result<Vec<String>> {
    let Some(first) = crates_files.first() else {
        return Ok(Vec::new());
    };
    let js = fs::read_to_string(html_dir.join(first))
        .with_context(|| format!("reading {}", html_dir.join(first).display()))?;

    let Some(keyword) = js.find("ALL_CRATES") else {
        return Ok(Vec::new());
    };
    let Some(open_relative) = js[keyword..].find('[') else {
        return Ok(Vec::new());
    };
    let open = keyword + open_relative;
    let Some(close_relative) = js[open..].find(']') else {
        return Ok(Vec::new());
    };
    let inner = &js[open + 1..open + close_relative];

    Ok(inner
        .split(',')
        .map(|item| item.trim().trim_matches(|ch| ch == '"' || ch == '\'').to_string())
        .filter(|item| !item.is_empty())
        .collect())
}

fn is_src_relative(relative: &Path) -> bool {
    if relative
        .components()
        .next()
        .map(|component| component.as_os_str() == "src")
        .unwrap_or(false)
    {
        return true;
    }

    if relative.components().count() == 1 {
        let name = relative
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        return name.starts_with("src-files") && name.ends_with(".js");
    }

    false
}

fn normalize_manifest_path(path: Option<PathBuf>) -> Option<PathBuf> {
    path.map(|path| {
        if path.is_dir() {
            path.join("Cargo.toml")
        } else {
            path
        }
    })
}

fn print_result(result: &staging::PublishResult) {
    if let Some(zip) = &result.zip_path {
        println!(
            "已生成: {} ({})",
            zip.display(),
            staging::format_bytes(result.archive_bytes)
        );
    }
    if let Some(dir) = &result.package_dir {
        println!("已生成目录: {}", dir.display());
    }
    println!(
        "共 {} 个文件，未压缩 {}",
        result.files,
        staging::format_bytes(result.bytes)
    );
}
