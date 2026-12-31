import struct
import unittest
import zlib

from noesis import Graph, Invalid, Op, encode
from noesis.bundle import MAX_PACKAGE, MAX_SOURCE, pack, unpack


HALT = Graph(0, {0: (Op.HALT,)})
BINARY = encode(HALT)


def frame(data, source_len, nsb_len=len(BINARY), flags=0, version=(1, 0), magic=b"NSP\x1a"):
    """Make malformed inputs that nevertheless satisfy the outer CRC."""
    prefix = struct.pack("<4sBBHII", magic, *version, flags, source_len, nsb_len)
    return prefix + struct.pack("<I", zlib.crc32(prefix + data)) + data


class PackageTests(unittest.TestCase):
    def test_plain_vector(self):
        raw = bytes.fromhex(
            "4e53501a01000000060000001f000000f68caa636f757420310a"
            "4e53421a010000000b000000000000009d09aafc0005000201010800020200")
        source, graph = unpack(raw)
        self.assertEqual(source, b"out 1\n")
        self.assertEqual(graph, Graph(0, {0: (Op.CONST, 0, 1, 1), 1: (Op.OUT, 0, 2), 2: (0,)}))
        self.assertEqual(encode(graph), raw[26:])

    def test_lossless_and_compact(self):
        original = "\ufeff# 单位是米\t \r\n宽 = 6  \n# e\u0301 ≠ é\r\nout 宽".encode()
        g = Graph(500, {500: (Op.CONST, 255, 1 - (1 << 4096), 3), 3: (Op.HALT,)})
        for source in (b"", original, original * 150, b"#" * MAX_SOURCE):
            with self.subTest(size=len(source)):
                raw = pack(source, g)
                self.assertLessEqual(len(raw), 20 + len(source) + len(encode(g)))
                self.assertEqual(unpack(raw), (source, g))
        self.assertEqual(pack(b"#" * 2048, g)[6], 1)

    def test_structure_does_not_imply_agreement(self):
        # This pair is deliberately inconsistent. Only the compiler can compare it.
        self.assertEqual(unpack(pack(b"out 42", HALT)), (b"out 42", HALT))

    def test_truncation_and_crc(self):
        for raw in [pack(b"", HALT), pack(b"# note\n" * 100, HALT)]:
            for i in range(len(raw)):
                with self.assertRaises(Invalid):
                    unpack(raw[:i])
                with self.assertRaises(Invalid):
                    unpack(raw[:i] + bytes([raw[i] ^ 1]) + raw[i + 1:])
            with self.assertRaises(Invalid):
                unpack(raw + b"!")

    def test_bounded_utf8_input(self):
        for source in (b"\xff", b"\xed\xa0\x80", b"x" * (MAX_SOURCE + 1)):
            with self.assertRaises(Invalid):
                pack(source, HALT)
            with self.assertRaises(Invalid):
                unpack(frame(source + BINARY, len(source)))
        with self.assertRaises(Invalid):
            unpack(b"x" * (MAX_PACKAGE + 1))

    def test_checks_beyond_crc(self):
        for case in [
            frame(BINARY, 0, magic=b"NSB\x1a"),
            frame(BINARY, 0, flags=2),
            frame(BINARY, 0, version=(2, 0)),
            frame(BINARY, 0, version=(1, 1)),
            frame(BINARY, 1),
            frame(BINARY + b"!", 0),
            frame(BINARY, 0, nsb_len=0xFFFFFFFF),
            frame(BINARY, 0xFFFFFFFF),
            frame(BINARY[:-1] + b"\x01", 0),
        ]:
            with self.subTest(header=case[:20]), self.assertRaises(Invalid):
                unpack(case)

    def test_strict_bounded_stream(self):
        stream = zlib.compress(b"X" * 4096 + BINARY)
        for encoded, size in [
            (stream[:-1], 4096),
            (stream + b"\0", 4096),
            (stream + stream, 4096),
            (stream, 4095),
            (stream, 4097),
            (stream[:-1] + bytes([stream[-1] ^ 1]), 4096),
            (zlib.compress(b"\xff" * 4096 + BINARY), 4096),
            (zlib.compress(b"\0" * (8 << 20)), 65536),
            (b"\x78\x9c" + b"!" * 20, 4096),
        ]:
            with self.subTest(length=len(encoded), size=size), self.assertRaises(Invalid):
                unpack(frame(encoded, size, flags=1))
