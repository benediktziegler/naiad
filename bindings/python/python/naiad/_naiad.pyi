# Type stubs for the native module. The public API is in __init__.py.
from typing import Optional

VERSION: str
UPSTREAM_MERMAID_VERSION: str

class RenderError(Exception): ...

def render(source: str, options: Optional[str] = None) -> tuple[str, str]: ...
def detect(source: str) -> Optional[str]: ...
