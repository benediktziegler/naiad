//! The `naiad` binary: see the [`naiad_cli`] library, which holds the command line.
//!
//! naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License (see
//! THIRD_PARTY_NOTICES).

use std::process::ExitCode;

fn main() -> ExitCode {
    // Run on a thread with the stack of Linux's and macOS's main thread: Windows gives the main
    // thread 1 MiB, which a debug build overflows while it checks options.
    let code = std::thread::Builder::new()
        .stack_size(naiad_cli::STACK_SIZE)
        .spawn(|| naiad_cli::run(std::env::args_os()))
        .expect("start the main thread")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
    ExitCode::from(code)
}
