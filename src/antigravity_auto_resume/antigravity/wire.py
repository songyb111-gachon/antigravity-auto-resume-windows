"""Bounded protobuf reads for Antigravity error payloads."""
from __future__ import annotations

from dataclasses import dataclass

# Check 4's error fields are small. Cap damaged or unexpectedly large records.
MAX_BYTES = 1024 * 1024
MAX_DEPTH = 8


def _varint(data: bytes, offset: int) -> tuple[int, int]:
    value = 0
    for shift in range(0, 70, 7):
        if offset >= len(data):
            break
        byte = data[offset]
        offset += 1
        if shift == 63 and byte > 1:
            break
        value |= (byte & 0x7f) << shift
        if byte < 0x80:
            return value, offset
    raise ValueError("Invalid protobuf varint")


@dataclass
class Message:
    fields: dict[int, list[int | bytes]]
    depth: int

    def one(self, number: int, kind: type) -> int | bytes | None:
        values = self.fields.get(number, ())
        if not values:
            return None
        if len(values) != 1 or not isinstance(values[0], kind):
            raise ValueError("Invalid protobuf field")
        return values[0]

    def text(self, number: int) -> str | None:
        value = self.one(number, bytes)
        return None if value is None else value.decode("utf-8")

    def child(self, data: object) -> Message:
        message = decode(data, depth=self.depth + 1)
        if message is None:
            raise ValueError("Unreadable protobuf message")
        return message


def decode(data: object, *, depth: int = 0) -> Message | None:
    """Decode varint and length-delimited fields, or return None on unreadable input."""
    if not isinstance(data, bytes) or len(data) > MAX_BYTES or not 0 <= depth <= MAX_DEPTH:
        return None
    fields: dict[int, list[int | bytes]] = {}
    offset = 0
    try:
        while offset < len(data):
            tag, offset = _varint(data, offset)
            number, kind = tag >> 3, tag & 7
            if not 0 < number < (1 << 29):
                return None
            value, offset = _varint(data, offset)
            if kind == 0:
                field = value
            elif kind == 2 and value <= len(data) - offset:
                field = data[offset:offset + value]
                offset += value
            else:
                return None
            fields.setdefault(number, []).append(field)
    except ValueError:
        return None
    return Message(fields, depth)
