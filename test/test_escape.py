# SPDX-License-Identifier: MPL-2.0
# Copyright ijl (2025)

import json

import pytest

import meteorjson


def test_issue565():
    assert (
        meteorjson.dumps("\n\r\u000b\f\u001c\u001d\u001e")
        == b'"\\n\\r\\u000b\\f\\u001c\\u001d\\u001e"'
    )


def test_0x00():
    assert meteorjson.dumps("\u0000") == b'"\\u0000"'


def test_0x01():
    assert meteorjson.dumps("\u0001") == b'"\\u0001"'


def test_0x02():
    assert meteorjson.dumps("\u0002") == b'"\\u0002"'


def test_0x03():
    assert meteorjson.dumps("\u0003") == b'"\\u0003"'


def test_0x04():
    assert meteorjson.dumps("\u0004") == b'"\\u0004"'


def test_0x05():
    assert meteorjson.dumps("\u0005") == b'"\\u0005"'


def test_0x06():
    assert meteorjson.dumps("\u0006") == b'"\\u0006"'


def test_0x07():
    assert meteorjson.dumps("\u0007") == b'"\\u0007"'


def test_0x08():
    assert meteorjson.dumps("\u0008") == b'"\\b"'


def test_0x09():
    assert meteorjson.dumps("\u0009") == b'"\\t"'


def test_0x0a():
    assert meteorjson.dumps("\u000a") == b'"\\n"'


def test_0x0b():
    assert meteorjson.dumps("\u000b") == b'"\\u000b"'


def test_0x0c():
    assert meteorjson.dumps("\u000c") == b'"\\f"'


def test_0x0d():
    assert meteorjson.dumps("\u000d") == b'"\\r"'


def test_0x0e():
    assert meteorjson.dumps("\u000e") == b'"\\u000e"'


def test_0x0f():
    assert meteorjson.dumps("\u000f") == b'"\\u000f"'


def test_0x10():
    assert meteorjson.dumps("\u0010") == b'"\\u0010"'


def test_0x11():
    assert meteorjson.dumps("\u0011") == b'"\\u0011"'


def test_0x12():
    assert meteorjson.dumps("\u0012") == b'"\\u0012"'


def test_0x13():
    assert meteorjson.dumps("\u0013") == b'"\\u0013"'


def test_0x14():
    assert meteorjson.dumps("\u0014") == b'"\\u0014"'


def test_0x15():
    assert meteorjson.dumps("\u0015") == b'"\\u0015"'


def test_0x16():
    assert meteorjson.dumps("\u0016") == b'"\\u0016"'


def test_0x17():
    assert meteorjson.dumps("\u0017") == b'"\\u0017"'


def test_0x18():
    assert meteorjson.dumps("\u0018") == b'"\\u0018"'


def test_0x19():
    assert meteorjson.dumps("\u0019") == b'"\\u0019"'


def test_0x1a():
    assert meteorjson.dumps("\u001a") == b'"\\u001a"'


def test_backslash():
    assert meteorjson.dumps("\\") == b'"\\\\"'


def test_quote():
    assert meteorjson.dumps('"') == b'"\\""'


@pytest.mark.parametrize(
    "size", [(1 << 20) - 1, 1 << 20, (1 << 20) + 1, (1 << 20) + 31]
)
def test_large_unescaped_string(size):
    value = {"media": "a" * size}
    expected = json.dumps(value, separators=(",", ":")).encode() + b"\n"
    assert meteorjson.dumps(value, option=meteorjson.OPT_APPEND_NEWLINE) == expected


@pytest.mark.parametrize("tail_size", [0, 1, 15, 16, 17, 31, 32, 33, 255])
def test_large_string_at_vector_boundaries(tail_size):
    # Count UTF-8 bytes when placing the end of the string around vector boundaries.
    size = (1 << 20) + tail_size
    text = "a" * (size - 2) + "é"
    value = ["prefix", {text: text}, "suffix"]
    expected = json.dumps(value, ensure_ascii=False, indent=2).encode() + b"\n"
    options = meteorjson.OPT_INDENT_2 | meteorjson.OPT_APPEND_NEWLINE
    assert meteorjson.dumps(value, option=options) == expected


@pytest.mark.parametrize(
    "offset", [0, 1, 15, 16, 17, 127, 128, 255, 256, 1 << 19, (1 << 20) + 2]
)
@pytest.mark.parametrize(
    "insert",
    ['"' * 320, "\\" * 320, "\x00" * 64, "☃"],
    ids=["quotes", "backslashes", "control-bytes", "utf8"],
)
def test_large_string_in_container(offset, insert):
    text = "a" * ((1 << 20) + 3)
    value = {
        "prefix": 123,
        "media": [text[:offset] + insert + text[offset:]],
        "suffix": 42,
    }
    expected = json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()
    assert meteorjson.dumps(value) == expected


@pytest.mark.parametrize(
    "suffix",
    ["\x00" * 64, '"' * 320, "\\" * 320],
    ids=["control-bytes", "quotes", "backslashes"],
)
def test_large_string_with_expanding_escape_suffix(suffix):
    # Each suffix expands by more bytes than the unescaped allocation's padding.
    text = "a" * ((1 << 20) - 32) + suffix
    value = {"media": text, "next": [1, 2]}
    expected = json.dumps(value, separators=(",", ":")).encode()
    assert meteorjson.dumps(value) == expected


def test_large_string_with_escapes_across_chunks():
    text = "a" * (1 << 19) + '"' + "é" * (1 << 16) + "\\" + "a" * (1 << 19)
    value = {"media": text, "next": [1, 2]}
    expected = json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()
    assert meteorjson.dumps(value) == expected
