"""Art Pipeline Suite — four-workspace MCP UI."""

from .aps_theme import apply_theme

# Panels snapshot theme colors at import, so the one dark look is in place before submodules load.
apply_theme()
