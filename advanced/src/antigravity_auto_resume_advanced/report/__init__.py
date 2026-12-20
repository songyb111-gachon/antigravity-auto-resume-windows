# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Compatibility report submission using the standard edition's own report reader.

The Dashboard previews the content-free file, checks the exact GitHub writes and requires
an explicit typed confirmation. The person's gh is invoked only for the project's repository.
The older report reader remains available to historical adapter tests only.
"""


def make(paths):
    """The compatibility report's code for the installation at `paths` (registry.CapabilityDef.make)."""
    from .flow import Flow
    return Flow(paths)
