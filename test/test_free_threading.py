# SPDX-License-Identifier: (Apache-2.0 OR MIT)

import sys
import threading

import meteorjson


def _text(i):
    return "é" * 40 + str(i)  # non-ASCII


class TestFreeThreading:
    def test_fragment_refcount(self):
        fragment, other = meteorjson.Fragment(b"1"), object()
        assert sys.getrefcount(fragment) == sys.getrefcount(other)

    def test_dumps_new_non_ascii_str_concurrently(self):
        # Each round, every thread encodes the same not-yet-encoded strs.
        box = []
        errors = []

        def refresh():
            box[:] = [[_text(i) for i in range(64)]]

        barrier = threading.Barrier(4, action=refresh)

        def reader():
            for _ in range(200):
                barrier.wait()
                try:
                    meteorjson.dumps(box[0])
                except Exception as exc:
                    errors.append(exc)

        threads = [threading.Thread(target=reader) for _ in range(4)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        assert not errors, errors[0]
