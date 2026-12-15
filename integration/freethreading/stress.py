# SPDX-License-Identifier: (Apache-2.0 OR MIT)
"""Free-threading stress scenarios for meteorjson.

Each scenario shares one object between threads that mutate it and threads
that call dumps() or loads() on it. Run one scenario per process so a crash
names it:

    python stress.py <scenario> [seconds]
    python stress.py all [seconds]
"""

import dataclasses
import datetime
import subprocess
import sys
import threading
import time
import uuid

import meteorjson


@dataclasses.dataclass
class DC:
    a: int = 1
    b: str = "x"


@dataclasses.dataclass(slots=True)
class SlotDC:
    a: int = 1
    b: str = "x"


def text(i):
    # Non-ASCII, so dumps() asks CPython for the UTF-8 form.
    return "é" * 50 + str(i)


def dumps(shared, **kwargs):
    return lambda: meteorjson.dumps(shared, **kwargs)


def loads_each(docs):
    def read():
        for doc in docs[0]:
            try:
                meteorjson.loads(doc)
            except meteorjson.JSONDecodeError:
                pass

    return read


# Each scenario returns (mutate(i), read()).


def scenario_list():
    shared = [text(i) for i in range(64)]

    def mutate(i):
        shared.append({"k": [i, text(i)]})
        if len(shared) > 256:
            del shared[:128]

    return mutate, dumps(shared)


def _dict(**kwargs):
    shared = {text(i): [text(i)] for i in range(64)}

    def mutate(i):
        shared[text(i % 512)] = [text(i)]
        shared.pop(text((i * 7) % 512), None)

    return mutate, dumps(shared, **kwargs)


def scenario_dict():
    return _dict()


def scenario_sort_keys():
    return _dict(option=meteorjson.OPT_SORT_KEYS)


def scenario_non_str_keys():
    shared = {i: text(i) for i in range(64)}

    def mutate(i):
        shared[i % 512] = [text(i)]
        shared.pop((i * 7) % 512, None)

    return mutate, dumps(shared, option=meteorjson.OPT_NON_STR_KEYS)


def scenario_nested():
    inner = [1, 2, 3]
    shared = {"inner": inner, "lst": [inner, {"x": inner}]}

    def mutate(i):
        inner.append(text(i))
        if len(inner) > 64:
            inner.clear()
        shared["lst"] = [inner, {"x": [text(i)]}]

    return mutate, dumps(shared, option=meteorjson.OPT_INDENT_2)


def scenario_dataclass():
    shared = [DC() for _ in range(8)] + [SlotDC() for _ in range(8)]

    def mutate(i):
        for o in shared:
            o.b = text(i)

    return mutate, dumps(shared)


def scenario_default():
    shared = {"items": [object()]}

    def mutate(i):
        shared["items"].append(object())
        if len(shared["items"]) > 64:
            shared["items"] = [object()]

    return mutate, dumps(shared, default=lambda _: [1, 2, 3])


def scenario_other_types():
    tz = datetime.timezone(datetime.timedelta(hours=-5))
    shared = {"dt": [], "uuid": [], "frag": []}

    def mutate(i):
        shared["dt"].append(datetime.datetime(2026, 1, 1 + i % 28, tzinfo=tz))
        shared["uuid"].append(uuid.uuid4())
        shared["frag"].append(meteorjson.Fragment(f'"{text(i)}"'))
        if len(shared["dt"]) > 32:
            for k in shared:
                shared[k] = shared[k][-4:]

    return mutate, dumps(shared)


def scenario_str_cache():
    # Fresh non-ASCII strs serialized by every thread at once, so several
    # threads fill each str's UTF-8 cache concurrently.
    box = [[]]

    def mutate(i):
        box[0] = [text(i) + "\U0001f600" * (i % 5) for i in range(256)]

    return mutate, lambda: meteorjson.dumps(box[0])


def scenario_loads():
    docs = [[]]

    def mutate(i):
        docs[0] = [meteorjson.dumps({text(i): [i, ""]}).decode() for i in range(64)]

    return mutate, loads_each(docs)


def scenario_loads_bytearray():
    doc = meteorjson.dumps([text(i) for i in range(64)])
    shared = bytearray(doc)

    def mutate(i):
        try:
            shared[:] = doc if i % 2 else doc[: i % len(doc)]
        except BufferError:
            pass

    return mutate, loads_each([[shared]])


SCENARIOS = {
    name.removeprefix("scenario_"): fn
    for name, fn in list(globals().items())
    if name.startswith("scenario_")
}


def run(name, seconds, readers=4, writers=2):
    mutate, read = SCENARIOS[name]()
    stop = threading.Event()
    errors = []

    def reader():
        while not stop.is_set():
            try:
                read()
            except Exception as exc:
                errors.append(exc)
                stop.set()

    def writer():
        i = 0
        while not stop.is_set():
            mutate(i)
            i += 1

    threads = [threading.Thread(target=reader) for _ in range(readers)]
    threads += [threading.Thread(target=writer) for _ in range(writers)]
    for t in threads:
        t.start()
    time.sleep(seconds)
    stop.set()
    for t in threads:
        t.join()
    if errors:
        sys.exit(f"{name}: {errors[0]!r}")


def main():
    assert not sys._is_gil_enabled()
    name = sys.argv[1]
    seconds = sys.argv[2] if len(sys.argv) > 2 else "2"
    if name != "all":
        run(name, float(seconds))
        return
    failed = 0
    for n in SCENARIOS:
        rc = subprocess.run([sys.executable, __file__, n, seconds]).returncode
        print(f"{n:16} {'ok' if rc == 0 else f'rc={rc}'}")
        failed += rc != 0
    sys.exit(failed != 0)


if __name__ == "__main__":
    main()
