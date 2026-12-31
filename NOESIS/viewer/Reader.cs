using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Numerics;
using System.Reflection;
using System.Text;

namespace NoesisViewer
{
    // Read-only NSB 1.0 decoder. No VM, shell or file associations are required.
    public sealed class Listing
    {
        public readonly string Code, Explained;
        public readonly byte[] Source;
        public readonly uint Entry;
        public readonly int Count, Size;

        internal Listing(string code, string explained, uint entry, int count, int size, byte[] source = null)
        {
            Code = code;
            Explained = explained;
            Source = source;
            Entry = entry;
            Count = count;
            Size = size;
        }

        public byte[] Export(bool expanded, bool notes)
        {
            if (Source != null && (!expanded || Code == null)) return Source;
            return Encoding.UTF8.GetBytes(notes ? Explained : Code);
        }
    }

    public static class Reader
    {
        const int MaxLength = (4 << 20) + 20;
        static readonly List<string[]> Schema = new List<string[]>();
        static readonly BigInteger Bound = BigInteger.One << 4096;
        static readonly CultureInfo Invariant = CultureInfo.InvariantCulture;

        static Reader()
        {
            Assembly app = typeof(Reader).Assembly;
            using (var isa = new StreamReader(app.GetManifestResourceStream("isa.tsv")))
            using (var help = new StreamReader(app.GetManifestResourceStream("help.txt")))
            {
                string row;
                while ((row = isa.ReadLine()) != null)
                {
                    string[] fields = row.Split(' ');
                    string note = help.ReadLine();
                    Check(note != null && note.StartsWith(fields[0] + " "), "指令表与说明不一致。");
                    Schema.Add(new[] { fields[0], fields[1].Trim('-'), note.Substring(fields[0].Length + 1) });
                }
                Check(help.ReadLine() == null, "指令说明条目过多。");
            }
        }

        static void Check(bool ok, string reason)
        {
            if (!ok) throw new InvalidDataException(reason);
        }

        static BigInteger Number(BinaryReader input, int bits)
        {
            BigInteger n = 0;
            for (int shift = 0; shift < bits; shift += 7)
            {
                int b = input.ReadByte();
                n |= (BigInteger)(b & 127) << shift;
                if (b < 128)
                {
                    Check((shift == 0 || b != 0) && (n >> bits).IsZero, "整数编码不规范或超出范围。");
                    return n;
                }
            }
            throw new InvalidDataException("整数过长。");
        }

        internal static uint Checksum(byte[] data)
        {
            uint crc = 0xffffffff;
            for (int i = 0; i < data.Length; ++i)
            {
                if (i >= 16 && i < 20) continue;
                crc ^= data[i];
                for (int bit = 0; bit < 8; ++bit)
                    crc = (crc & 1) == 0 ? crc >> 1 : (crc >> 1) ^ 0xedb88320;
            }
            return ~crc;
        }

        public static Listing Open(string path)
        {
#if READABLE
            string extension = Path.GetExtension(path).ToLowerInvariant();
            if (extension == ".ns" || extension == ".nsp")
                return Readable.Open(path, extension == ".nsp");
#endif
            byte[] data;
            using (var file = new BinaryReader(File.OpenRead(path)))
            {
                long size = file.BaseStream.Length;
                Check(size >= 20 && size <= MaxLength, "文件长度不符合 NSB 1.0 规范。");
                data = file.ReadBytes((int)size);
                Check(data.Length == size, "文件读取不完整。");
            }
            return Decode(data);
        }

        internal static Listing Decode(byte[] data)
        {
            Check(data.Length >= 20 && data.Length <= MaxLength, "NSB 长度超出范围。");
            using (var input = new BinaryReader(new MemoryStream(data, false)))
            {
                Check(input.ReadUInt32() == 0x1a42534e, "请选择 NOESIS 的 .nsb 二进制文件。");
                Check(input.ReadUInt32() == 1, "当前仅支持 NSB 1.0，且标志位须为零。");
                Check(input.ReadUInt32() == data.Length - 20, "文件声明的长度与实际长度不符。");
                uint entry = input.ReadUInt32();
                Check(input.ReadUInt32() == Checksum(data), "CRC 校验失败，文件可能已损坏。");
                var ids = new HashSet<uint>();
                var targets = new List<uint>();
                string first = "@ " + entry.ToString(Invariant);
                var plain = new StringBuilder(first + "\n");
                var explained = new StringBuilder(first.PadRight(27) + " # 从这里指定的节点开始执行\n");
                uint previous = 0;
                while (input.BaseStream.Position < data.Length)
                {
                    uint id = (uint)Number(input, 32);
                    Check(ids.Count < 65536 && (ids.Count == 0 || id > previous), "节点过多、重复或未按编号递增。");
                    previous = id;
                    ids.Add(id);
                    int op = input.ReadByte();
                    Check(op < Schema.Count, "节点 " + id + " 的指令编号未知。");
                    string[] rule = Schema[op];
                    var line = new StringBuilder(id.ToString(Invariant) + " " + rule[0]);
                    object[] args = new object[rule[1].Length];
                    for (int i = 0; i < args.Length; ++i)
                    {
                        char role = rule[1][i];
                        string value;
                        if (role == 'e')
                        {
                            uint target = (uint)Number(input, 32);
                            targets.Add(target);
                            value = target.ToString(Invariant);
                        }
                        else if (role == 'k')
                        {
                            BigInteger z = Number(input, 4097);
                            BigInteger k = z.IsEven ? z >> 1 : -(z >> 1) - 1;
                            Check(BigInteger.Abs(k) < Bound, "整数常量超出 4096 位。");
                            value = k.ToString(Invariant);
                        }
                        else value = input.ReadByte().ToString(Invariant);
                        line.Append(' ').Append(value);
                        args[i] = (role == 'e' ? "#" : role == 'k' ? "" : "r") + value;
                    }
                    string text = line.ToString();
                    plain.Append(text).Append('\n');
                    explained.Append(text.PadRight(27)).Append(" # ")
                             .AppendFormat(Invariant, rule[2], args).Append('\n');
                }
                Check(ids.Contains(entry), "入口节点不存在。");
                foreach (uint target in targets)
                    Check(ids.Contains(target), "跳转目标 " + target + " 不存在。");
                return new Listing(plain.ToString(), explained.ToString(), entry, ids.Count, data.Length);
            }
        }
    }
}
