//! `naiad`: render Mermaid diagrams to SVG, text, PNG or JPEG from the command line.
//!
//! The command line lives in this library so that other packages can ship it: the `naiad`
//! binary of this crate calls [`run`], and so does the `naiad` command of the Python package.
//!
//! ```text
//! naiad render diagram.mmd -o diagram.svg
//! naiad render diagram.mmd -o diagram.png --scale 2
//! naiad render diagram.mmd -o diagram.jpg --background '#f8f8f8' --quality 85
//! naiad render diagram.mmd --format ascii --charset ascii --width 80
//! cat diagram.mmd | naiad render > diagram.svg
//! naiad render diagram.mmd --options '{"pie":{"legendPosition":"bottom"}}'
//! naiad render big.mmd --options '{"limits":{"maxSourceLength":200000}}'
//! naiad detect diagram.mmd
//! naiad check docs/ README.md                # every diagram, also in Markdown, RST, AsciiDoc, Org
//! naiad check --output-format github docs/   # annotations in GitHub Actions
//! naiad lsp                                  # a language server for editors
//! ```
//!
//! naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License (see
//! THIRD_PARTY_NOTICES).

use std::ffi::OsString;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand, ValueEnum};
use naiad::{Diagnostic, Error, Options};

mod cache;
mod check;
mod check_command;
mod extract;
#[doc(hidden)]
pub mod fuzzing;
mod highlight;
mod keywords;
mod lsp;
mod position;
mod report;
mod settings;

use extract::Format as DocFormat;
use position::LineIndex;
use report::OutputFormat;

/// Render Mermaid diagrams to SVG, text, PNG or JPEG, without a browser.
#[derive(Parser)]
#[command(name = "naiad", version, about, long_about = None)]
#[command(after_help = format!("Reproduces mermaid@{}.", naiad::UPSTREAM_MERMAID_VERSION))]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Render a diagram to SVG, to text with `--format ascii`, or to a PNG or JPEG image.
    Render {
        /// The diagram source; `-` or nothing reads standard input.
        input: Option<PathBuf>,
        /// Where to write the output; `-` or nothing writes standard output.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Output format: `svg`, `ascii` for text in character cells (flowcharts, sequence, ER,
        /// info, packet, kanban and ishikawa diagrams), `png` or `jpeg`. Without it, the output file's extension decides
        /// (`.png`, `.jpg`, `.jpeg`), else SVG.
        #[arg(short, long, value_enum)]
        format: Option<Format>,
        /// Text glyph set: Unicode box drawing (default) or pure ASCII. Wins over
        /// `ascii.charset` in the options.
        #[arg(long, value_enum)]
        charset: Option<Charset>,
        /// Text: fit into this many columns (wins over `ascii.maxWidth`). Images: this many
        /// pixels wide (wins over `--scale` and `raster.width`).
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
        width: Option<u32>,
        /// Images: pixels per SVG unit, such as 2 for high-density screens (default 1). Wins
        /// over `raster.scale`.
        #[arg(long, value_name = "FACTOR")]
        scale: Option<f64>,
        /// Images: the background, a CSS colour (default `white`; `transparent` for a
        /// see-through PNG). Wins over `raster.background`.
        #[arg(long, value_name = "COLOR")]
        background: Option<String>,
        /// JPEG quality from 1 to 100 (default 90). Wins over `raster.quality`.
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=100))]
        quality: Option<u8>,
        /// Images: a font file (TrueType, OpenType or a collection) to draw text with, for
        /// font families other than the built-in Liberation Sans. Repeatable.
        #[arg(long, value_name = "FILE")]
        font: Vec<PathBuf>,
        /// SVG: literal colours instead of CSS variables and a fixed size, for renderers
        /// without CSS custom properties such as usvg and resvg (naiad's own, not Mermaid's
        /// output).
        #[arg(long)]
        flat: bool,
        /// Render options as JSON, or `@path` to read them from a file. Mermaid's config
        /// shape, with the integrator's keys: `limits` raises or lowers the resource limits
        /// (`{"limits":{"maxSourceLength":200000,"maxEdges":null}}`, `null` for none).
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
    /// Check diagrams for errors and warnings: `.mmd` files, and every Mermaid block in
    /// Markdown (MyST, Quarto, MDX), reStructuredText (Sphinx), AsciiDoc and Org files.
    ///
    /// Settings come from the nearest `naiad.toml` or `[tool.naiad]` in `pyproject.toml`.
    /// Exits with 0 when nothing is wrong, 1 when a diagram has an error (or a warning, with
    /// `--deny-warnings`), and 2 for a usage error or a file that cannot be read.
    Check {
        /// Files and folders to check (folders are walked, respecting `.gitignore`); `-` or
        /// nothing reads standard input.
        inputs: Vec<PathBuf>,
        /// How to print what is found.
        #[arg(long, value_enum, default_value_t = OutputFormat::Human)]
        output_format: OutputFormat,
        /// The format of standard input, and of files whose extension names none.
        #[arg(long, value_name = "FORMAT", value_parser = parse_format)]
        lang: Option<DocFormat>,
        /// The name of standard input in the output; its extension picks its format.
        #[arg(long, value_name = "PATH")]
        stdin_filename: Option<PathBuf>,
        /// Render options as JSON, or `@path`; they replace the settings file's.
        #[arg(long, value_name = "JSON")]
        options: Option<String>,
        /// The settings file to use (`naiad.toml`, or `pyproject.toml` for `[tool.naiad]`).
        #[arg(long, value_name = "FILE", conflicts_with = "isolated")]
        config: Option<PathBuf>,
        /// Ignore settings files.
        #[arg(long)]
        isolated: bool,
        /// A warning code not to report, such as `PIE_DUPLICATE_SLICE`. Repeatable.
        #[arg(long, value_name = "CODE")]
        allow: Vec<String>,
        /// Fail on warnings too.
        #[arg(long)]
        deny_warnings: bool,
        /// Do not print the summary line on standard error.
        #[arg(short, long)]
        quiet: bool,
        /// Check every file, without reading or writing the cache.
        #[arg(long)]
        no_cache: bool,
        /// Where to keep the cache (default: `.naiad_cache` next to the settings file, or
        /// `$NAIAD_CACHE_DIR`).
        #[arg(long, value_name = "DIR")]
        cache_dir: Option<PathBuf>,
    },
    /// Run a language server (LSP) on standard input and output, for editors: diagnostics
    /// in Mermaid files and in the Mermaid blocks of Markdown, reStructuredText, AsciiDoc and
    /// Org files, completion and hover of the diagram keyword, and syntax highlighting.
    Lsp {
        /// Render options as JSON, or `@path`; they replace the settings file's.
        #[arg(long, value_name = "JSON")]
        options: Option<String>,
        /// Accepted for editors that pass it; the server always uses standard input and
        /// output.
        #[arg(long, hide = true)]
        stdio: bool,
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
    /// A PNG image.
    Png,
    /// A JPEG image.
    #[value(alias = "jpg")]
    Jpeg,
}

impl Format {
    /// The format an output file's extension names.
    fn of_path(path: Option<&Path>) -> Option<Self> {
        let ext = path?.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "svg" => Some(Self::Svg),
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            _ => None,
        }
    }

    fn is_image(self) -> bool {
        matches!(self, Self::Png | Self::Jpeg)
    }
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

/// A `--lang` value.
fn parse_format(name: &str) -> Result<DocFormat, String> {
    DocFormat::from_name(name).ok_or_else(|| format!("use one of {}", settings::format_names()))
}

/// Exit codes.
pub(crate) const EXIT_INVALID_DIAGRAM: u8 = 1;
pub(crate) const EXIT_USAGE: u8 = 2;

/// The stack size of the threads the CLI runs on: 8 MiB, the main thread's on Linux and macOS.
pub const STACK_SIZE: usize = 8 << 20;

/// Runs the command line on `args` (the program name first, as `std::env::args_os` gives
/// it) and returns the process exit code: 0 on success, 1 for a diagram that does not render
/// or a source with no diagram type, 2 for a usage error. Output, errors and warnings go to
/// standard output and standard error; this never exits the process.
pub fn run<I, T>(args: I) -> u8
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let mut cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        // `--help` and `--version` arrive here too, with exit code 0.
        Err(e) => return clap_exit(&e),
    };
    if let Command::Render {
        format,
        output,
        charset,
        width,
        scale,
        background,
        quality,
        font,
        flat,
        ..
    } = &mut cli.command
    {
        let f = *format.get_or_insert(Format::of_path(output.as_deref()).unwrap_or(Format::Svg));
        let image_flags =
            scale.is_some() || background.is_some() || quality.is_some() || !font.is_empty();
        let conflict = if f != Format::Ascii && charset.is_some() {
            Some("--charset applies to text output only; add --format ascii")
        } else if f == Format::Svg && width.is_some() {
            Some("--width applies to text and image output only; add --format ascii, png or jpeg")
        } else if !f.is_image() && image_flags {
            Some(
                "--scale, --background, --quality and --font apply to images only; add --format png or jpeg",
            )
        } else if f != Format::Svg && *flat {
            Some("--flat applies to SVG output only")
        } else if f == Format::Png && quality.is_some() {
            Some("--quality applies to JPEG output only")
        } else if scale.is_some_and(|s| !(s.is_finite() && s > 0.0)) {
            Some("--scale must be a number above 0")
        } else {
            None
        };
        if let Some(message) = conflict {
            use clap::CommandFactory;
            let e = Cli::command().error(clap::error::ErrorKind::ArgumentConflict, message);
            return clap_exit(&e);
        }
    }
    match run_cli(cli) {
        Ok(()) => 0,
        Err(code) => code,
    }
}

/// Prints a clap error (or the help or version text) and returns its exit code.
fn clap_exit(e: &clap::Error) -> u8 {
    // Printing can fail only on a closed stream, which leaves nothing to report to.
    let _ = e.print();
    let _ = io::stdout().flush();
    u8::try_from(e.exit_code()).unwrap_or(EXIT_USAGE)
}

fn run_cli(cli: Cli) -> Result<(), u8> {
    match cli.command {
        Command::Render {
            input,
            output,
            format,
            charset,
            width,
            scale,
            background,
            quality,
            font,
            flat,
            options,
            id,
            error_format,
            quiet,
        } => {
            let format = format.unwrap_or(Format::Svg);
            if format.is_image() && is_std(output.as_deref()) && io::stdout().is_terminal() {
                eprintln!("error: not writing an image to a terminal; pass --output FILE");
                return Err(EXIT_USAGE);
            }
            let (name, src) = read_input(input.as_deref())?;
            let mut opts = parse_options(options.as_deref())?;
            if let Some(id) = id {
                opts.id = id;
            }
            if format.is_image() {
                let fonts = font
                    .iter()
                    .map(|path| {
                        fs::read(path).map_err(|e| {
                            eprintln!("error: cannot read font {}: {e}", path.display());
                            EXIT_USAGE
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let fonts: Vec<&[u8]> = fonts.iter().map(Vec::as_slice).collect();
                if let Some(s) = scale {
                    opts.raster.scale = Some(s.into());
                }
                if let Some(w) = width {
                    opts.raster.width = Some(w.into());
                }
                if let Some(b) = background {
                    opts.raster.background = Some(b.into());
                }
                if let Some(q) = quality {
                    opts.raster.quality = Some(q.into());
                }
                let locator = LineIndex::new(&src);
                let about_options = opts.warnings();
                let image_format = if format == Format::Png {
                    naiad::ImageFormat::Png
                } else {
                    naiad::ImageFormat::Jpeg
                };
                return match naiad::render_image_with_fonts(&src, &opts, image_format, &fonts) {
                    Ok(r) => {
                        if !quiet {
                            for w in &r.warnings {
                                report_warning(&name, &locator, w, error_format, &about_options);
                            }
                        }
                        write_bytes(output.as_deref(), &r.data)
                    }
                    Err(e) => {
                        report(&name, &locator, &e, error_format);
                        Err(EXIT_INVALID_DIAGRAM)
                    }
                };
            }
            let locator = LineIndex::new(&src);
            let about_options = opts.warnings();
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
            } else if flat {
                naiad::render_flat_svg_with_warnings(&src, &opts).map(|r| (r.svg, r.warnings))
            } else {
                naiad::render_with_warnings(&src, &opts).map(|r| (r.svg, r.warnings))
            };
            match result {
                Ok((out, warnings)) => {
                    if !quiet {
                        for w in &warnings {
                            report_warning(&name, &locator, w, error_format, &about_options);
                        }
                    }
                    write_output(output.as_deref(), &out)
                }
                Err(e) => {
                    report(&name, &locator, &e, error_format);
                    Err(EXIT_INVALID_DIAGRAM)
                }
            }
        }
        Command::Check {
            inputs,
            output_format,
            lang,
            stdin_filename,
            options,
            config,
            isolated,
            allow,
            deny_warnings,
            quiet,
            no_cache,
            cache_dir,
        } => match check_command::run(check_command::Args {
            inputs,
            output_format,
            lang,
            stdin_filename,
            options,
            config,
            isolated,
            allow,
            deny_warnings,
            quiet,
            no_cache,
            cache_dir,
        }) {
            0 => Ok(()),
            code => Err(code),
        },
        Command::Lsp { options, stdio: _ } => {
            let options = options
                .as_deref()
                .map(|o| parse_options(Some(o)))
                .transpose()?;
            match lsp::run(options) {
                0 => Ok(()),
                code => Err(code),
            }
        }
        Command::Detect { input } => {
            let (_, src) = read_input(input.as_deref())?;
            match naiad::detect(&src) {
                // Through `write_output`: a closed standard output is an error, not a panic.
                Some(id) => write_output(None, id),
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

pub(crate) fn parse_options(arg: Option<&str>) -> Result<Options, u8> {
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

fn write_bytes(path: Option<&Path>, data: &[u8]) -> Result<(), u8> {
    let result = if is_std(path) {
        io::stdout().lock().write_all(data)
    } else {
        fs::write(path.expect("not standard output"), data)
    };
    result.map_err(|e| {
        eprintln!("error: cannot write the output: {e}");
        EXIT_USAGE
    })
}

fn report(name: &str, src: &LineIndex<'_>, e: &Error, format: ErrorFormat) {
    match format {
        ErrorFormat::Json => eprintln!("{}", serde_json::to_string(e).expect("errors serialize")),
        ErrorFormat::Human => match e {
            Error::Parse { diagnostics } => {
                for d in diagnostics {
                    eprintln!("{}", report::human(name, src, d));
                }
            }
            other => eprintln!("{name}: error: {other}"),
        },
    }
}

/// A warning on standard error. Warnings about the options (`about_options`, or any
/// `OPTION_`/`RASTER_` code) have no place in the source, so they name `<options>` instead of
/// a line and column. As JSON, a warning carries
/// `"kind":"warning"`, which tells it apart from an error object.
fn report_warning(
    name: &str,
    src: &LineIndex<'_>,
    d: &Diagnostic,
    format: ErrorFormat,
    about_options: &[Diagnostic],
) {
    match format {
        ErrorFormat::Json => {
            let mut json = serde_json::to_value(d).expect("diagnostics serialize");
            json["kind"] = "warning".into();
            eprintln!("{json}");
        }
        ErrorFormat::Human
            if d.code.starts_with("OPTION_")
                || d.code.starts_with("RASTER_")
                || about_options.contains(d) =>
        {
            eprintln!("<options>: warning[{}]: {}", d.code, d.message);
        }
        ErrorFormat::Human => eprintln!("{}", report::human(name, src, d)),
    }
}
