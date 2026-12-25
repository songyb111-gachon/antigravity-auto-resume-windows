# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""The models pool_switch goes on with, for the Dashboard's Advanced features page (AdvancedModels.cs).

`agy models` is asked by the page alone, once it shows the card: the names Antigravity offers in each quota pool. It
starts no turn and costs no quota. A pick is kept as an id; whether Antigravity still offers it is looked at again by the
engine before every send (engine/models.py), so one that went away waits instead of being sent.
"""
from __future__ import annotations

from antigravity_auto_resume.antigravity import quota
from antigravity_auto_resume.domain import pools

from ..engine import models, poolswitch
from ..state import Refused, StaleGeneration, StateError
from ..vocabulary import Refusal, WordingKey
from .asked import _refused

# The pool a model belongs to, and the key its pick is kept under.
PICKS = {pools.POOL_CLAUDE_GPT: WordingKey.POOL_SWITCH_TO_CLAUDE, pools.POOL_GEMINI: WordingKey.POOL_SWITCH_TO_GEMINI}
# A person looks at the page meanwhile, and the bridge answers nothing else: `agy models` takes about five seconds.
LIST_SECONDS = 20


def _listed(runtime) -> dict | None:
    paths = runtime.paths
    lister = models.ModelLister(cwd=paths.home, locate=quota.agy_path,
                                runner=lambda exe, cwd: quota.run_agy(exe, cwd, timeout=LIST_SECONDS, command=("models",)))
    found = lister.list_models()[1]
    if found is None:
        return None
    return {pool: [{"id": model, "name": name} for model, name in found.items() if pools.model_prefix_pool(model) == pool]
            for pool in PICKS}


def view(runtime, listing) -> dict:
    """advanced-models: {"picked": {pool: id or None}, "models": {pool: [{"id", "name"}]} or None, "generation"}; `models` is
    None where the list was not asked for, or could not be read - `read` tells which."""
    if runtime.registry.get(poolswitch.CAPABILITY) is None:
        return _refused(Refusal.UNKNOWN_CAPABILITY, runtime)
    if type(listing) is not bool:
        return _refused(Refusal.INVALID_REQUEST, runtime)
    try:
        kept = runtime.state.wordings(poolswitch.CAPABILITY)
        found = {"done": True, "refusal": None, "generation": runtime.state.meta()["generation"],
                 "picked": {pool: kept.get(key) for pool, key in PICKS.items()}}
    except StateError:
        return _refused(Refusal.STATE_UNAVAILABLE, runtime)
    return dict(found, read=listing, models=_listed(runtime) if listing else None)


def pick(runtime, pool, model, generation) -> dict:
    """advanced-model-pick: the model to go on with in `pool`, or none (`model` None), against the generation the page
    read. OPTION_INVALID for one that is not of that pool."""
    if runtime.registry.get(poolswitch.CAPABILITY) is None:
        return _refused(Refusal.UNKNOWN_CAPABILITY, runtime)
    if pool not in PICKS or not (model is None or pools.model_prefix_pool(model) == pool):
        return _refused(Refusal.OPTION_INVALID, runtime)
    try:
        after = runtime.state.set_wording(poolswitch.CAPABILITY, PICKS[pool], model, generation=generation,
                                          actor="dashboard")
    except Refused as error:
        return _refused(error.refusal, runtime)
    except StaleGeneration:
        return _refused(Refusal.STALE_GENERATION, runtime)
    except StateError:
        return _refused(Refusal.STATE_UNAVAILABLE, runtime)
    return {"done": True, "refusal": None, "generation": after}
