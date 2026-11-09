//! `naiad`: render Mermaid diagrams to SVG or text from the command line.
//!
//! ```text
//! naiad render diagram.mmd -o diagram.svg
//! naiad render diagram.mmd --format ascii --charset ascii --width 80
//! cat diagram.mmd | naiad render > diagram.svg
//! naiad render diagram.mmd --options '{"pie":{"legendPosition":"bottom"}}'
//! naiad detect diagram.mmd
//! ```

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use naiad::{Diagnostic, Error, Options, Severity};

/// Render Mermaid diagrams to SVG or text, without a browser.
#[derive(Parser)]
#[command(name = "naiad", version, about, long_about = None)]
#[command(after_help = format!("Reproduces mermaid@{}.", naiad::UPSTREAM_MERMAID_VERSION))]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Render a diagram to SVG, or to text with `--format ascii`.
    Render {
        /// The diagram source; `-` or nothing reads standard input.
        input: Option<PathBuf>,
        /// Where to write the output; `-` or nothing writes standard output.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Output format: `svg`, or `ascii` for text in character cells (flowcharts, sequence and ER diagrams).
        #[arg(short, long, value_enum, default_value_t = Format::Svg)]
        format: Format,
        /// Text glyph set: Unicode box drawing (default) or pure ASCII. Wins over
        /// `ascii.charset` in the options.
        #[arg(long, value_enum)]
        charset: Option<Charset>,
        /// Fit text output into this many columns. Wins over `ascii.maxWidth` in the options.
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
        width: Option<u32>,
        /// Render options as JSON, or `@path` to read them from a file.
        #[arg(long, value_name = "JSON")]
        options: Option<String>,
        /// The render id: the prefix of element ids inside the SVG. Overrides `options`.
        #[arg(long)]
        id: Option<String>,
        /// How to print errors and warnings.
        #[arg(long, value_enum, default_value_t = ErrorFormat::Human)]
        error_format: ErrorFormat,
        /// Do not print warnings (refused links, ignored config, unknown option keys, …).
        #[arg(short, long)]
        quiet: bool,
    },
    /// Print the diagram type of a source (`pie`, `flowchart`, …).
    Detect {
        /// The diagram source; `-` or nothing reads standard input.
        input: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    /// An SVG document.
    Svg,
    /// Text in character cells.
    Ascii,
}

#[derive(Clone, Copy, ValueEnum)]
enum Charset {
    /// Unicode box drawing.
    Unicode,
    /// Pure ASCII.
    Ascii,
}

#[derive(Clone, Copy, ValueEnum)]
enum ErrorFormat {
    /// `file:line:column: error[CODE]: message`.
    Human,
    /// The error, or each warning, as JSON on one line.
    Json,
}

/// Exit codes.
const EXIT_INVALID_DIAGRAM: u8 = 1;
const EXIT_USAGE: u8 = 2;

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Command::Render {
        format: Format::Svg,
        charset,
        width,
        ..
    } = &cli.command
        && (charset.is_some() || width.is_some())
    {
        use clap::CommandFactory;
        Cli::command()
            .error(
                clap::error::ErrorKind::ArgumentConflict,
                "--charset and --width apply to text output only; add --format ascii",
            )
            .exit();
    }
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => ExitCode::from(code),
    }
}

fn run(cli: Cli) -> Result<(), u8> {
    match cli.command {
        Command::Render {
            input,
            output,
            format,
            charset,
            width,
            options,
            id,
            error_format,
            quiet,
        } => {
            let (name, src) = read_input(input.as_deref())?;
            let mut opts = parse_options(options.as_deref())?;
            if let Some(id) = id {
                opts.id = id;
            }
            let result = if format == Format::Ascii {
                let overrides = naiad::AsciiConfig {
                    charset: charset.map(|c| {
                        match c {
                            Charset::Unicode => "unicode",
                            Charset::Ascii => "ascii",
                        }
                        .into()
                    }),
                    max_width: width.map(Into::into),
                    ..naiad::AsciiConfig::default()
                };
                naiad::render_ascii_with_overrides(&src, &opts, &overrides)
                    .map(|r| (r.text, r.warnings))
            } else {
                naiad::render_with_warnings(&src, &opts).map(|r| (r.svg, r.warnings))
            };
            match result {
                Ok((out, warnings)) => {
                    if !quiet {
                        for w in &warnings {
                            report_warning(&name, &src, w, error_format);
                        }
                    }
                    write_output(output.as_deref(), &out)
                }
                Err(e) => {
                    report(&name, &src, &e, error_format);
                    Err(EXIT_INVALID_DIAGRAM)
                }
            }
        }
        Command::Detect { input } => {
            let (_, src) = read_input(input.as_deref())?;
            match naiad::detect(&src) {
                Some(id) => {
                    println!("{id}");
                    Ok(())
                }
                None => {
                    eprintln!("error: no diagram type detected");
                    Err(EXIT_INVALID_DIAGRAM)
                }
            }
        }
    }
}

fn is_std(path: Option<&Path>) -> bool {
    path.is_none_or(|p| p.as_os_str() == "-")
}

fn read_input(path: Option<&Path>) -> Result<(String, String), u8> {
    if is_std(path) {
        let mut src = String::new();
        io::stdin().read_to_string(&mut src).map_err(|e| {
            eprintln!("error: cannot read standard input: {e}");
            EXIT_USAGE
        })?;
        return Ok(("<stdin>".into(), src));
    }
    let path = path.expect("not standard input");
    let src = fs::read_to_string(path).map_err(|e| {
        eprintln!("error: cannot read {}: {e}", path.display());
        EXIT_USAGE
    })?;
    Ok((path.display().to_string(), src))
}

fn parse_options(arg: Option<&str>) -> Result<Options, u8> {
    let Some(arg) = arg else {
        return Ok(Options::default());
    };
    let json = match arg.strip_prefix('@') {
        Some(path) => fs::read_to_string(path).map_err(|e| {
            eprintln!("error: cannot read options file {path}: {e}");
            EXIT_USAGE
        })?,
        None => arg.to_owned(),
    };
    Options::from_json(&json).map_err(|e| {
        eprintln!("error: invalid options: {e}");
        EXIT_USAGE
    })
}

fn write_output(path: Option<&Path>, svg: &str) -> Result<(), u8> {
    let result = if is_std(path) {
        let mut out = io::stdout().lock();
        out.write_all(svg.as_bytes())
            .and_then(|()| out.write_all(b"\n"))
    } else {
        fs::write(path.expect("not standard output"), format!("{svg}\n"))
    };
    result.map_err(|e| {
        eprintln!("error: cannot write the output: {e}");
        EXIT_USAGE
    })
}

fn report(name: &str, src: &str, e: &Error, format: ErrorFormat) {
    match format {
        ErrorFormat::Json => eprintln!("{}", serde_json::to_string(e).expect("errors serialize")),
        ErrorFormat::Human => match e {
            Error::Parse { diagnostics } => {
                for d in diagnostics {
                    eprintln!("{}", human(name, src, d));
                }
            }
            other => eprintln!("{name}: error: {other}"),
        },
    }
}

/// A warning on standard error. Warnings about the options have no place in the source, so
/// they name `<options>` instead of a line and column. As JSON, a warning carries
/// `"kind":"warning"`, which tells it apart from an error object.
fn report_warning(name: &str, src: &str, d: &Diagnostic, format: ErrorFormat) {
    match format {
        ErrorFormat::Json => {
            let mut json = serde_json::to_value(d).expect("diagnostics serialize");
            json["kind"] = "warning".into();
            eprintln!("{json}");
        }
        ErrorFormat::Human if d.code.starts_with("OPTION_") => {
            eprintln!("<options>: warning[{}]: {}", d.code, d.message);
        }
        ErrorFormat::Human => eprintln!("{}", human(name, src, d)),
    }
}

/// `name:line:column: error[CODE]: message`, with a 1-based line and column in characters.
fn human(name: &str, src: &str, d: &Diagnostic) -> String {
    let at = d.range.start.min(src.len());
    let before = src.get(..at).unwrap_or(src);
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    let severity = match d.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    };
    format!(
        "{name}:{line}:{column}: {severity}[{}]: {}",
        d.code, d.message
    )
}
