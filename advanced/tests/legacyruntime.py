"""Test constructors for the preserved adapter capabilities."""
from antigravity_auto_resume_advanced.runtime import Runtime as ProductRuntime
from antigravity_auto_resume_advanced.state import AdvancedState as ProductState
from advanced.tests.legacyregistry import REGISTRY


class Runtime(ProductRuntime):
    def __init__(self, paths, *, registry=REGISTRY, **options):
        super().__init__(paths, registry=registry, **options)


class AdvancedState(ProductState):
    def __init__(self, paths, *, registry=REGISTRY, **options):
        super().__init__(paths, registry=registry, **options)
