"""Explicit access to the preserved v0.6.26 capability definitions for adapter tests."""
from antigravity_auto_resume_advanced import registry as product
from antigravity_auto_resume_advanced.measured import MEASURED

# With this port's own beside them, so the page tests draw its card too.
REGISTRY = product.Registry(product.DEFINITIONS + product.offered(MEASURED) + product.on_an_installation() + (product.POOL_SWITCH,))


def everything():
    """Every definition including ones that waited on a measurement or installation."""
    return product.Registry(product.DEFINITIONS + tuple(definition for definition, _ in product.WAITING)
                            + product.INSTALLED_ONLY + (product.POOL_SWITCH,))


def __getattr__(name):
    return getattr(product, name)
