"""Two independent Antigravity 2.0 quota pools: Gemini vs Claude and GPT (re-exported from domain/pools.py)."""
from __future__ import annotations

from ..domain.pools import (  # noqa: F401
    KNOWN_POOLS,
    POOL_CLAUDE_GPT,
    POOL_GEMINI,
    POOL_UNKNOWN,
    STORED_POOLS,
    pool_for_model,
    pool_ready,
    pool_usage,
)
