"""The ``naiad`` command: ``naiad render diagram.mmd -o diagram.svg``, or ``python -m naiad``.

It runs the same command line as the Rust ``naiad`` binary (see ``naiad --help``), from the
extension module.
"""

from __future__ import annotations

import signal
import sys
from typing import Optional, Sequence

from . import _naiad


def main(argv: Optional[Sequence[str]] = None) -> int:
    """Runs the command line on ``argv`` (default: ``sys.argv[1:]``) and returns the exit
    code: 0 on success, 1 for a diagram that does not render, 2 for a usage error.

    The command reads and writes the process's standard streams directly, so call it from a
    script entry point rather than with redirected ``sys.stdout``.
    """
    args = sys.argv[1:] if argv is None else list(argv)
    # The command runs in native code: let Ctrl-C end the process (as it ends the Rust binary)
    # instead of waiting for Python's handler, which only runs between bytecodes.
    if hasattr(signal, "SIGINT"):
        signal.signal(signal.SIGINT, signal.SIG_DFL)
    sys.stdout.flush()
    sys.stderr.flush()
    return _naiad.cli(["naiad", *args])


if __name__ == "__main__":
    sys.exit(main())
