# Type stubs for the native module. The public API is in __init__.py.
from typing import Optional

VERSION: str
UPSTREAM_MERMAID_VERSION: str

class RenderError(Exception): ...

def render(
    source: str, options: Optional[str] = None, flat: bool = False
) -> tuple[str, str]: ...
def render_ascii(
    source: str, options: Optional[str] = None
) -> tuple[str, int, int, str]: ...
def render_image(
    source: str,
    format: str,
    options: Optional[str] = None,
    fonts: Optional[list[bytes]] = None,
) -> tuple[bytes, int, int, str]: ...
def detect(source: str) -> Optional[str]: ...
def cli(args: list[str]) -> int: ...
