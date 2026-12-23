//! The NIF behind the `naiad` Elixir package (`Naiad.Native`).
//!
//! Options arrive as Elixir terms (maps or keyword lists, atom or string keys, snake_case or
//! camelCase) and are turned into the JSON form of [`naiad::Options`]; errors go back as
//! plain maps that `Naiad.Error` wraps. Rendering runs on a dirty CPU scheduler.

use rustler::types::atom;
use rustler::types::tuple::get_tuple;
use rustler::{Encoder, Env, NifResult, Term, TermType};
use serde_json::{Map, Number, Value};

/// The allocator of this library's own allocations, not of its host's: a render makes many
/// small, short-lived ones, which mimalloc serves faster than the system's allocator.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod atoms {
    rustler::atoms! {
        ok,
        error,
        kind,
        message,
        diagnostics,
        diagram,
        code,
        severity,
        range,
        start,
        end,
        parse,
        unknown_diagram,
        unsupported_diagram,
        invalid_options,
        internal,
        unsupported_format,
        format,
        warning,
    }
}

/// The deepest nesting of maps and lists `to_json` reads, so a hostile options term cannot
/// overflow the dirty scheduler's stack. Real options nest two or three levels deep.
const MAX_OPTIONS_DEPTH: usize = 32;

/// `{:ok, svg, warnings}` or `{:error, %{kind: …, message: …, …}}`. `flat` renders the flat
/// SVG (`naiad::render_flat_svg`): literal colours and a fixed size.
#[rustler::nif(schedule = "DirtyCpu")]
fn render<'a>(env: Env<'a>, source: &str, options: Term<'a>, flat: bool) -> NifResult<Term<'a>> {
    let options = match read_options(options) {
        Ok(options) => options,
        Err(reason) => return invalid_options(env, &reason),
    };
    let result = if flat {
        naiad::render_flat_svg_with_warnings(source, &options)
    } else {
        naiad::render_with_warnings(source, &options)
    };
    Ok(match result {
        Ok(rendered) => {
            let warnings = encode_diagnostics(env, &rendered.warnings)?;
            (atoms::ok(), rendered.svg, warnings).encode(env)
        }
        Err(e) => (atoms::error(), encode_error(env, &e)?).encode(env),
    })
}

/// `{:ok, text, columns, rows, warnings}` or `{:error, %{kind: …, message: …, …}}`: the
/// diagram drawn as text, as upstream's `renderAscii`.
#[rustler::nif(schedule = "DirtyCpu")]
fn render_ascii<'a>(env: Env<'a>, source: &str, options: Term<'a>) -> NifResult<Term<'a>> {
    let options = match read_options(options) {
        Ok(options) => options,
        Err(reason) => return invalid_options(env, &reason),
    };
    Ok(match naiad::render_ascii_with_warnings(source, &options) {
        Ok(rendered) => {
            let warnings = encode_diagnostics(env, &rendered.warnings)?;
            (
                atoms::ok(),
                rendered.text,
                rendered.columns,
                rendered.rows,
                warnings,
            )
                .encode(env)
        }
        Err(e) => (atoms::error(), encode_error(env, &e)?).encode(env),
    })
}

/// `{:ok, image, width, height, warnings}` or `{:error, %{kind: …, message: …, …}}`: the
/// diagram drawn as a PNG or JPEG (`format` is `"png"`, `"jpeg"` or `"jpg"`), with `fonts`
/// (font file binaries) added to the built-in Liberation Sans.
#[rustler::nif(schedule = "DirtyCpu")]
fn render_image<'a>(
    env: Env<'a>,
    source: &str,
    format: &str,
    options: Term<'a>,
    fonts: Vec<rustler::Binary<'a>>,
) -> NifResult<Term<'a>> {
    let options = match read_options(options) {
        Ok(options) => options,
        Err(reason) => return invalid_options(env, &reason),
    };
    let Some(format) = naiad::ImageFormat::from_name(format) else {
        return invalid_options(
            env,
            &format!("unknown image format {format:?}; use \"png\" or \"jpeg\""),
        );
    };
    let fonts: Vec<&[u8]> = fonts.iter().map(|b| b.as_slice()).collect();
    Ok(
        match naiad::render_image_with_fonts(source, &options, format, &fonts) {
            Ok(image) => {
                let warnings = encode_diagnostics(env, &image.warnings)?;
                let mut data = rustler::NewBinary::new(env, image.data.len());
                data.as_mut_slice().copy_from_slice(&image.data);
                (
                    atoms::ok(),
                    rustler::Binary::from(data),
                    image.width,
                    image.height,
                    warnings,
                )
                    .encode(env)
            }
            Err(e) => (atoms::error(), encode_error(env, &e)?).encode(env),
        },
    )
}

fn read_options(options: Term<'_>) -> Result<naiad::Options, String> {
    to_json(options, 0, Keys::Camel)
        .and_then(|json| naiad::Options::from_json_value(json).map_err(|e| e.to_string()))
}

/// `{:error, %{kind: :invalid_options, message: …}}`.
fn invalid_options<'a>(env: Env<'a>, reason: &str) -> NifResult<Term<'a>> {
    let error = Term::map_from_pairs(
        env,
        &[
            (
                atoms::kind().encode(env),
                atoms::invalid_options().encode(env),
            ),
            (
                atoms::message().encode(env),
                format!("invalid naiad options: {reason}").encode(env),
            ),
        ],
    )?;
    Ok((atoms::error(), error).encode(env))
}

fn encode_diagnostics<'a>(env: Env<'a>, list: &[naiad::Diagnostic]) -> NifResult<Vec<Term<'a>>> {
    list.iter().map(|d| encode_diagnostic(env, d)).collect()
}

/// The diagram type as a string (`"pie"`, …), or `nil`. On a dirty scheduler: it reads the
/// whole source, which may be large.
#[rustler::nif(schedule = "DirtyCpu")]
fn detect(source: &str) -> Option<&'static str> {
    naiad::detect(source)
}

/// The Mermaid release whose output naiad reproduces.
#[rustler::nif]
fn upstream_mermaid_version() -> &'static str {
    naiad::UPSTREAM_MERMAID_VERSION
}

/// A naiad error as a map with atom keys; diagnostics become maps with a `{start, end}` range.
fn encode_error<'a>(env: Env<'a>, error: &naiad::Error) -> NifResult<Term<'a>> {
    let message = error.to_string().encode(env);
    let mut pairs = vec![(atoms::message().encode(env), message)];
    match error {
        naiad::Error::UnknownDiagram => {
            pairs.push((
                atoms::kind().encode(env),
                atoms::unknown_diagram().encode(env),
            ));
        }
        naiad::Error::UnsupportedDiagram { diagram } => {
            pairs.push((
                atoms::kind().encode(env),
                atoms::unsupported_diagram().encode(env),
            ));
            pairs.push((atoms::diagram().encode(env), diagram.encode(env)));
        }
        naiad::Error::Parse { diagnostics } => {
            pairs.push((atoms::kind().encode(env), atoms::parse().encode(env)));
            let list = encode_diagnostics(env, diagnostics)?;
            pairs.push((atoms::diagnostics().encode(env), list.encode(env)));
        }
        naiad::Error::UnsupportedFormat { diagram, format } => {
            pairs.push((
                atoms::kind().encode(env),
                atoms::unsupported_format().encode(env),
            ));
            pairs.push((atoms::diagram().encode(env), diagram.encode(env)));
            pairs.push((atoms::format().encode(env), format.encode(env)));
        }
        naiad::Error::Internal { .. } => {
            pairs.push((atoms::kind().encode(env), atoms::internal().encode(env)));
        }
        // `naiad::Error` may grow variants; report them by their serde tag.
        #[allow(unreachable_patterns)]
        other => {
            let kind = serde_json::to_value(other)
                .ok()
                .and_then(|v| v.get("kind").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_default();
            pairs.push((atoms::kind().encode(env), kind.encode(env)));
        }
    }
    Term::map_from_pairs(env, &pairs)
}

fn encode_diagnostic<'a>(env: Env<'a>, d: &naiad::Diagnostic) -> NifResult<Term<'a>> {
    let severity = match d.severity {
        naiad::Severity::Error => atoms::error(),
        naiad::Severity::Warning => atoms::warning(),
    };
    Term::map_from_pairs(
        env,
        &[
            (atoms::code().encode(env), d.code.encode(env)),
            (atoms::message().encode(env), d.message.encode(env)),
            (atoms::severity().encode(env), severity.encode(env)),
            (
                atoms::range().encode(env),
                (d.range.start, d.range.end).encode(env),
            ),
        ],
    )
}

/// How [`to_json`] writes the keys of a map or keyword list.
#[derive(Clone, Copy, PartialEq)]
enum Keys {
    /// camelCase, as every option key.
    Camel,
    /// The root `iconPacks` list: its items are packs.
    Packs,
    /// One `{name, icons}` pack: camelCase keys, its `icons` (Iconify JSON) verbatim.
    Pack,
    /// As written: the icon names and keys of a pack's Iconify JSON.
    Verbatim,
}

impl Keys {
    /// The mode of the value under `key`, at `depth`.
    fn under(self, key: &str, depth: usize) -> Keys {
        match self {
            Keys::Camel if depth == 0 && key == "iconPacks" => Keys::Packs,
            Keys::Pack if key == "icons" => Keys::Verbatim,
            Keys::Verbatim => Keys::Verbatim,
            _ => Keys::Camel,
        }
    }
}

/// Converts an Elixir term to JSON. Maps and keyword lists become objects with camelCase
/// keys, except the Iconify JSON of the `iconPacks`, whose keys stay as written; atoms other
/// than `true`, `false` and `nil` become strings.
fn to_json(term: Term<'_>, depth: usize, keys: Keys) -> Result<Value, String> {
    if depth > MAX_OPTIONS_DEPTH {
        return Err(format!(
            "options nest deeper than {MAX_OPTIONS_DEPTH} levels"
        ));
    }
    match term.get_type() {
        TermType::Atom => {
            if term == atom::nil().to_term(term.get_env()) {
                return Ok(Value::Null);
            }
            if let Ok(b) = term.decode::<bool>() {
                return Ok(Value::Bool(b));
            }
            Ok(Value::String(
                term.atom_to_string().map_err(|_| "bad atom")?,
            ))
        }
        TermType::Binary => term
            .decode::<String>()
            .map(Value::String)
            .map_err(|_| "strings must be UTF-8".to_owned()),
        TermType::Integer => term
            .decode::<i64>()
            .map(|i| Value::Number(i.into()))
            .map_err(|_| "integer out of range".to_owned()),
        TermType::Float => term
            .decode::<f64>()
            .ok()
            .and_then(Number::from_f64)
            .map(Value::Number)
            .ok_or_else(|| "bad float".to_owned()),
        TermType::Map => {
            let mut object = Map::new();
            for (key, value) in term
                .decode::<rustler::MapIterator>()
                .map_err(|_| "bad map")?
            {
                let key = key_string(key, keys != Keys::Verbatim)?;
                let value = to_json(value, depth + 1, keys.under(&key, depth))?;
                object.insert(key, value);
            }
            Ok(Value::Object(object))
        }
        TermType::List => {
            let items: Vec<Term<'_>> = term.decode().map_err(|_| "improper list")?;
            let keyword = !items.is_empty()
                && items
                    .iter()
                    .all(|item| get_tuple(*item).is_ok_and(|t| t.len() == 2 && t[0].is_atom()));
            if keyword {
                let mut object = Map::new();
                for item in items {
                    let pair = get_tuple(item).map_err(|_| "bad keyword list")?;
                    let key = key_string(pair[0], keys != Keys::Verbatim)?;
                    let value = to_json(pair[1], depth + 1, keys.under(&key, depth))?;
                    object.insert(key, value);
                }
                Ok(Value::Object(object))
            } else {
                items
                    .into_iter()
                    .map(|item| {
                        let mode = if keys == Keys::Packs {
                            Keys::Pack
                        } else {
                            keys
                        };
                        to_json(item, depth + 1, mode)
                    })
                    .collect::<Result<_, _>>()
                    .map(Value::Array)
            }
        }
        other => Err(format!("unsupported value of type {other:?}")),
    }
}

/// A map key as a string, camelCase when `camel`: `:legend_position` and `"legend_position"`
/// become `"legendPosition"`.
fn key_string(key: Term<'_>, camel: bool) -> Result<String, String> {
    let raw = if key.is_atom() {
        key.atom_to_string().map_err(|_| "bad atom key")?
    } else {
        key.decode::<String>()
            .map_err(|_| "map keys must be atoms or strings")?
    };
    if !camel {
        return Ok(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut upper = false;
    for c in raw.chars() {
        if c == '_' && !out.is_empty() {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

rustler::init!("Elixir.Naiad.Native");
