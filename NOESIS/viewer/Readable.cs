using System;
using System.IO;
using System.IO.Compression;
using System.Text;

namespace NoesisViewer
{
    // Read the source bytes and decode the embedded NSB without evaluating either.
    internal static class Readable
    {
        const int MaxSource = 1 << 20;
        const int MaxNsb = (4 << 20) + 20;
        const int Header = 20;
        const int MaxPackage = Header + MaxSource + MaxNsb;
        static readonly UTF8Encoding Utf8 = new UTF8Encoding(false, true);

        internal static Listing Open(string path, bool archive)
        {
            using (var file = new BinaryReader(File.OpenRead(path)))
            {
                long length = file.BaseStream.Length;
                if (length > (archive ? MaxPackage : MaxSource))
                    throw new InvalidDataException("文件超过大小上限。");
                byte[] raw = file.ReadBytes((int)length);
                if (raw.Length != length) throw new EndOfStreamException();
                if (archive) return FromPackage(raw);
                Utf8.GetCharCount(raw);
                return new Listing(null, null, 0, 0, raw.Length, raw);
            }
        }

        static Listing FromPackage(byte[] raw)
        {
            if (raw.Length < Header || BitConverter.ToUInt32(raw, 0) != 0x1a50534e ||
                BitConverter.ToUInt16(raw, 4) != 1 || BitConverter.ToUInt16(raw, 6) > 1)
                throw new InvalidDataException("NSP 文件标识、版本或标志位错误。");
            int sourceLen = BitConverter.ToInt32(raw, 8);
            int nsbLen = BitConverter.ToInt32(raw, 12);
            if (sourceLen < 0 || sourceLen > MaxSource || nsbLen < 22 || nsbLen > MaxNsb)
                throw new InvalidDataException("NSP 源码或 NSB 长度超出范围。");
            if (Reader.Checksum(raw) != BitConverter.ToUInt32(raw, 16))
                throw new InvalidDataException("NSP CRC 校验失败，文件可能已损坏。");
            int total = sourceLen + nsbLen;
            bool compressed = raw[6] == 1;
            byte[] data = compressed ? Inflate(raw, total) : raw;
            int start = compressed ? 0 : Header;
            if (data.Length != total + start) throw new InvalidDataException("NSP 载荷长度错误。");
            byte[] source = new byte[sourceLen];
            byte[] nsb = new byte[nsbLen];
            Buffer.BlockCopy(data, start, source, 0, sourceLen);
            Utf8.GetCharCount(source);
            Buffer.BlockCopy(data, start + sourceLen, nsb, 0, nsbLen);
            Listing graph = Reader.Decode(nsb);
            return new Listing(graph.Code, graph.Explained, graph.Entry, graph.Count, raw.Length, source);
        }

        // Keep the final DEFLATE byte separate so buffered reads cannot swallow
        // trailing bytes. Running out before the end marker is a format error.
        sealed class DeflateInput : MemoryStream
        {
            internal DeflateInput(byte[] raw)
                : base(raw, Header + 2, raw.Length - Header - 6, false) {}

            public override int Read(byte[] buffer, int offset, int count)
            {
                int left = (int)(Length - Position);
                if (count == 0) return 0;
                if (left == 0) throw new InvalidDataException("NSP 压缩流被截断。");
                return base.Read(buffer, offset, Math.Min(count, Math.Max(1, left - 1)));
            }
        }

        static byte[] Inflate(byte[] raw, int size)
        {
            // Framework DeflateStream reads raw DEFLATE, so check the zlib wrapper here.
            int n = raw.Length - Header;
            if (n <= 6 || n >= size || raw[Header] != 0x78 || (raw[Header + 1] & 32) != 0 ||
                ((raw[Header] << 8) + raw[Header + 1]) % 31 != 0)
                throw new InvalidDataException("NSP 压缩载荷的大小或格式错误。");
            byte[] plain = new byte[size];
            using (var src = new DeflateInput(raw))
            using (var stream = new DeflateStream(src, CompressionMode.Decompress))
            {
                int offset = 0;
                while (offset < size)
                {
                    int count = stream.Read(plain, offset, size - offset);
                    if (count == 0) throw new InvalidDataException("NSP 解压结果过短。");
                    offset += count;
                }
                if (stream.ReadByte() != -1 || src.Position != src.Length)
                    throw new InvalidDataException("NSP 解压长度超出声明或含尾随数据。");
            }
            uint a = 1, b = 0;
            foreach (byte x in plain)
            {
                a = (a + x) % 65521;
                b = (b + a) % 65521;
            }
            uint expected = 0;
            for (int i = raw.Length - 4; i < raw.Length; ++i)
                expected = (expected << 8) | raw[i];
            if (expected != ((b << 16) | a)) throw new InvalidDataException("NSP 压缩数据校验失败。");
            return plain;
        }
    }
}
