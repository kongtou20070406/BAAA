"""Extract selected members of the game's LZ4 UnityFS player archive."""

import bisect
import io
import struct

import lz4.block


def read(stream, fmt):
    return struct.unpack(fmt, stream.read(struct.calcsize(fmt)))


def string(stream):
    value = bytearray()
    while (char := stream.read(1)) != b"\0":
        if not char:
            raise EOFError("Unterminated UnityFS string")
        value.extend(char)
    return value.decode()


def decompress(data, size, flags):
    compression = flags & 63
    if compression == 0:
        return data
    if compression in (2, 3):
        return lz4.block.decompress(data, uncompressed_size=size)
    raise ValueError(f"Unsupported UnityFS compression {compression}")


class PlayerArchive:
    def __init__(self, path):
        self.path = path
        with path.open("rb") as stream:
            if string(stream) != "UnityFS" or read(stream, ">I")[0] < 7:
                raise ValueError("Expected modern UnityFS player archive")
            string(stream)
            self.unity_version = string(stream)
            _, packed, size, flags = read(stream, ">QIII")
            start = (stream.tell() + 15) // 16 * 16
            if flags & 128:
                stream.seek(-packed, 2)
            else:
                stream.seek(start)
            table = io.BytesIO(decompress(stream.read(packed), size, flags))
            offset = start if flags & 128 else stream.tell()
            if flags & 512:
                offset = (offset + 15) // 16 * 16
            table.seek(16)
            self.blocks, self.starts = [], []
            raw = 0
            for _ in range(read(table, ">I")[0]):
                size, packed, flags = read(table, ">IIH")
                self.blocks.append((offset, size, packed, flags))
                self.starts.append(raw)
                offset += packed
                raw += size
            self.files = {}
            for _ in range(read(table, ">I")[0]):
                offset, size, _ = read(table, ">QQI")
                self.files[string(table)] = (offset, size)

    def extract(self, name, directory):
        path = directory / name
        start, size = self.files[name]
        end = start + size
        with self.path.open("rb") as src, path.open("wb") as out:
            index = bisect.bisect_right(self.starts, start) - 1
            while index < len(self.starts) and self.starts[index] < end:
                offset, length, packed, flags = self.blocks[index]
                src.seek(offset)
                block = decompress(src.read(packed), length, flags)
                pos = self.starts[index]
                out.write(block[max(0, start - pos):end - pos])
                index += 1
        if path.stat().st_size != size:
            raise ValueError(f"Incomplete archive member {name}")
        return path
