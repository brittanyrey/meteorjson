# SPDX-License-Identifier: MPL-2.0
# Copyright ijl (2018-2026)

import functools
import lzma
import os
import sys
import sysconfig
from pathlib import Path

IS_FREETHREADING = bool(sysconfig.get_config_var("Py_GIL_DISABLED"))

SUPPORTS_MEMORYVIEW = not IS_FREETHREADING

SUPPORTS_BYTEARRAY = not IS_FREETHREADING

SUPPORTS_GETREFCOUNT = sys.implementation == "cpython"

SUPPORTS_FROZENDICT = sys.version_info.minor >= 15

numpy = None  # type: ignore
try:
    import numpy  # type: ignore # noqa: F401
except ImportError:
    pass

pandas = None  # type: ignore
try:
    import pandas  # type: ignore # noqa: F401
except ImportError:
    pass

import pytest

import meteorjson

data_dir = os.path.join(os.path.dirname(__file__), "../data")


def read_fixture_bytes(filename, subdir=None):
    if subdir is None:
        path = Path(data_dir, filename)
    else:
        path = Path(data_dir, subdir, filename)
    if path.suffix == ".xz":
        contents = lzma.decompress(path.read_bytes())
    else:
        contents = path.read_bytes()
    return contents


# Cached with functools.cache rather than a check-then-set dict so tests can
# read fixtures from parallel threads on free-threaded builds.
@functools.cache
def read_fixture_str(filename, subdir=None):
    return read_fixture_bytes(filename, subdir).decode("utf-8")


@functools.cache
def read_fixture_obj(filename):
    return meteorjson.loads(read_fixture_str(filename))


needs_data = pytest.mark.skipif(
    not Path(data_dir).exists(),
    reason="Test depends on ./data dir that contains fixtures",
)
