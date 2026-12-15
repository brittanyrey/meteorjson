# SPDX-License-Identifier: (Apache-2.0 OR MIT)

import sys

import meteorjson


class TestFreeThreading:
    def test_fragment_refcount(self):
        fragment, other = meteorjson.Fragment(b"1"), object()
        assert sys.getrefcount(fragment) == sys.getrefcount(other)
