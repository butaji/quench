#!/usr/bin/env python3
"""The clean-run environment and the fresh image copy shared by the benchmark and AOT tools.

CLEAN_ENV is the environment every measured run starts with: the inherited one minus the variables that change what
a run does. The shell gates read the same variable list through lib/clean-env.sh (`clean_env`).
"""
import os, shutil, tempfile

CLEAN_ENV_UNSET = ("BUN_OPTIONS", "NODE_OPTIONS", "QUENCH_TRACE")
CLEAN_ENV = {k: v for k, v in os.environ.items() if k not in CLEAN_ENV_UNSET}


def fresh_copy(image, work):
    """A new copy of `image` in its own new directory under `work`, so no earlier run's files sit beside it."""
    copy = os.path.join(tempfile.mkdtemp(dir=work), os.path.basename(image))
    shutil.copy2(image, copy)
    return copy
