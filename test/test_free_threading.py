# SPDX-License-Identifier: (Apache-2.0 OR MIT)

import dataclasses
import gc
import json
import sys
import threading
import time
import weakref

import pytest

import meteorjson

from .util import IS_FREETHREADING


def _race(mutate, serialize, seconds=0.5):
    """Calls `serialize` from 4 threads while another thread calls `mutate`."""
    stop = threading.Event()
    errors = []

    def reader():
        while not stop.is_set():
            try:
                serialize()
            except Exception as exc:
                errors.append(exc)
                stop.set()

    def writer():
        i = 0
        while not stop.is_set():
            mutate(i)
            i += 1

    threads = [threading.Thread(target=reader) for _ in range(4)]
    threads.append(threading.Thread(target=writer))
    for t in threads:
        t.start()
    time.sleep(seconds)
    stop.set()
    for t in threads:
        t.join()
    assert not errors, errors[0]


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

    def test_dumps_list_mutated_concurrently(self):
        shared = [_text(i) for i in range(64)]

        def mutate(i):
            shared.append({"k": [_text(i)]})
            if len(shared) > 256:
                del shared[:128]

        _race(mutate, lambda: meteorjson.dumps(shared))

    def test_dumps_dict_mutated_concurrently(self):
        shared = {_text(i): [_text(i)] for i in range(64)}

        def mutate(i):
            shared[_text(i % 512)] = [_text(i)]
            shared.pop(_text((i * 7) % 512), None)

        _race(mutate, lambda: meteorjson.dumps(shared))

    @pytest.mark.skipif(not IS_FREETHREADING, reason="GIL builds borrow items")
    def test_default_clears_list(self):
        lst = [object()] + [_text(i) for i in range(100)]
        assert meteorjson.dumps(lst, default=lambda _: lst.clear()) == b"[null]"

    @pytest.mark.skipif(not IS_FREETHREADING, reason="GIL builds borrow items")
    def test_default_clears_dict(self):
        d = {"a": object(), **{str(i): _text(i) for i in range(100)}}
        assert meteorjson.dumps(d, default=lambda _: d.clear()) == b'{"a":null}'

    @pytest.mark.skipif(not IS_FREETHREADING, reason="GIL builds borrow items")
    @pytest.mark.parametrize(
        "option", [meteorjson.OPT_SORT_KEYS, meteorjson.OPT_NON_STR_KEYS]
    )
    def test_default_clears_collected_dict(self, option):
        # These paths collect every item before writing any; "!" is first.
        def build():
            return {"!": None, **{f"k{i}": [_text(i)] for i in range(100)}}

        sort = option == meteorjson.OPT_SORT_KEYS
        expected = json.dumps(
            build(), sort_keys=sort, ensure_ascii=False, separators=(",", ":")
        )
        d = build()
        d["!"] = object()
        out = meteorjson.dumps(d, option=option, default=lambda _: d.clear())
        assert out == expected.encode()

    def test_dataclass_freed_after_dumps(self):
        def dump_point():
            @dataclasses.dataclass
            class Point:
                x: int = 1

            assert meteorjson.dumps(Point()) == b'{"x":1}'
            return weakref.ref(Point)

        point_type = dump_point()
        gc.collect()
        assert point_type() is None

    def test_type_made_dataclass_after_dumps(self):
        class Point:
            x: int = 1

        # Each attribute lookup assigns the type a version tag if it has none.
        assert Point().x == 1
        with pytest.raises(meteorjson.JSONEncodeError):
            meteorjson.dumps(Point())
        dataclasses.dataclass(Point)
        assert Point().x == 1
        assert meteorjson.dumps(Point()) == b'{"x":1}'

    def test_sorted_keys_owned_by_another_thread(self):
        # Built at runtime so the leaves are mortal and owned by this thread.
        leaves = (
            int("9223372036854775813"),
            _text(0),
            float("1.25"),
            -(2 ** int("40")),
        )
        value = {f"k{c}": leaf for c, leaf in zip("badc", leaves, strict=True)}
        results = []
        for option in (meteorjson.OPT_SORT_KEYS, meteorjson.OPT_NON_STR_KEYS):
            thread = threading.Thread(
                target=lambda o=option: results.append(
                    meteorjson.dumps(value, option=o)
                )
            )
            thread.start()
            thread.join()
        compact = {"ensure_ascii": False, "separators": (",", ":")}
        assert results == [
            json.dumps(value, sort_keys=True, **compact).encode(),
            json.dumps(value, **compact).encode(),
        ]

    def test_loads_bytearray_resized_concurrently(self):
        doc = meteorjson.dumps([_text(i) for i in range(64)])
        shared = bytearray(doc)

        def mutate(i):
            try:
                shared[:] = doc if i % 2 else doc[: i % len(doc)]
            except BufferError:
                pass

        def parse():
            try:
                meteorjson.loads(shared)
            except meteorjson.JSONDecodeError:
                pass

        _race(mutate, parse)
