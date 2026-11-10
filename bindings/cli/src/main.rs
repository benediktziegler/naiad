//! The `naiad` binary: see the [`naiad_cli`] library, which holds the command line.
//!
//! naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License (see
//! THIRD_PARTY_NOTICES).

use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(naiad_cli::run(std::env::args_os()))
}
