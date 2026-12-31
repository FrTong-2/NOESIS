"""NSP 1.0: a byte-exact UTF-8 source and a normal NSB, with bounded decoding.

This layer validates the two representations independently. The compiler must
rebuild the source and compare its graph before claiming that they correspond.
"""
from struct import Struct
import zlib

from .core import Graph, HEADER as NSB_HEADER, Invalid, MAX_BYTES, check, decode, encode


MAGIC = b"NSP\x1a"
HEADER = Struct("<4sBBHIII")
MAX_SOURCE = 1 << 20
_MAX_NSB = NSB_HEADER.size + MAX_BYTES
MAX_PACKAGE = HEADER.size + MAX_SOURCE + _MAX_NSB


def _validate_source(source: bytes) -> None:
    check(isinstance(source, bytes) and len(source) <= MAX_SOURCE,
          "NSP 需要不超过 1 MiB 的源码字节串")
    try:
        source.decode("utf-8")  # Validate only. Preserve BOM, line endings and spelling.
    except UnicodeDecodeError as exc:
        raise Invalid(f"NSP 源码在字节偏移 {exc.start} 处不符合 UTF-8 编码") from exc


def pack(source: bytes, graph: Graph) -> bytes:
    """Store source and graph without ever increasing the payload by compression."""
    _validate_source(source)
    check(isinstance(graph, Graph), "NSP 需要已验证的计算图")
    nsb = encode(graph)
    plain = source + nsb
    compressed = zlib.compress(plain, level=9)
    use_zip = len(compressed) < len(plain)
    data = compressed if use_zip else plain
    prefix = HEADER.pack(MAGIC, 1, 0, use_zip, len(source), len(nsb), 0)[:-4]
    crc = zlib.crc32(data, zlib.crc32(prefix))
    return prefix + crc.to_bytes(4, "little") + data


def _inflate(data: bytes, size: int) -> bytes:
    # Exactly one zlib stream with a 32 KiB window and no preset dictionary.
    check(6 < len(data) < size and data[0] == 0x78 and not (data[1] & 0x20),
          "NSP 压缩载荷的大小或格式错误")
    stream = zlib.decompressobj()
    try:
        # One extra byte detects overflow. Never use flush() to drain a large tail.
        plain = stream.decompress(data, size + 1)
    except zlib.error as exc:
        raise Invalid("NSP 压缩流损坏") from exc
    check(len(plain) == size and stream.eof and not stream.unconsumed_tail and not stream.unused_data,
          "NSP 解压长度不符、流被截断或含尾随数据")
    return plain


def unpack(raw: bytes) -> tuple[bytes, Graph]:
    """Recover the original bytes and structural graph, without executing either."""
    check(isinstance(raw, bytes) and HEADER.size <= len(raw) <= MAX_PACKAGE,
          "NSP 归档大小错误")
    magic, major, minor, flags, ns_size, nsb_size, crc = HEADER.unpack_from(raw)
    check((magic, major, minor) == (MAGIC, 1, 0) and flags in (0, 1),
          "NSP 文件标识、版本或标志位错误")
    check(ns_size <= MAX_SOURCE and NSB_HEADER.size + 2 <= nsb_size <= _MAX_NSB,
          "NSP 源码或 NSB 长度超出范围")
    data = raw[HEADER.size:]
    check(zlib.crc32(data, zlib.crc32(raw[:HEADER.size - 4])) == crc, "NSP CRC 校验失败")
    size = ns_size + nsb_size
    if flags:
        data = _inflate(data, size)
    else:
        check(len(data) == size, "NSP 载荷长度错误")
    source = data[:ns_size]
    _validate_source(source)
    return source, decode(data[ns_size:])
