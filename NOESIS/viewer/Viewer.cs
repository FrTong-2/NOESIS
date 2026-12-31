using System;
using System.Drawing;
using System.IO;
using System.Text;
using System.Windows.Forms;

namespace NoesisViewer
{
    sealed class Viewer : Form
    {
        readonly TextBox code = new TextBox();
        readonly Label status = new Label();
        readonly CheckBox notes = new CheckBox();
        readonly CheckBox expand = new CheckBox();
        readonly ComboBox samples = new ComboBox();
        readonly string examples = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "examples");
#if READABLE
        readonly string readable = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "readable");
        readonly string showcase = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "showcase");
        const string Filter = "NOESIS 文件 (*.ns, *.nsp, *.nsb)|*.ns;*.nsp;*.nsb|所有文件 (*.*)|*.*";
#else
        const string Filter = "NOESIS 二进制程序 (*.nsb)|*.nsb|所有文件 (*.*)|*.*";
#endif
        readonly Button copy, save;
        string current;
        Listing listing;

        [STAThread]
        static void Main(string[] args)
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Application.Run(new Viewer(args.Length > 0 ? args[0] : null));
        }

        static Button ActionButton(string name, EventHandler action)
        {
            var button = new Button {
                Text = name, AutoSize = true, FlatStyle = FlatStyle.Flat, Cursor = Cursors.Hand,
                BackColor = Color.White, ForeColor = Color.FromArgb(23, 58, 76),
                Padding = new Padding(8, 3, 8, 3), Margin = new Padding(0, 0, 10, 0)
            };
            button.FlatAppearance.BorderColor = Color.FromArgb(190, 208, 216);
            button.Click += action;
            return button;
        }

        public Viewer(string startup)
        {
            Text = "NOESIS  ·  代码查看器";
            StartPosition = FormStartPosition.CenterScreen;
            AutoScaleMode = AutoScaleMode.Dpi;
            Font = new Font("Microsoft YaHei UI", 10);
            ClientSize = new Size(1020, 655);
            MinimumSize = new Size(650, 400);
            BackColor = Color.FromArgb(241, 246, 248);
            ForeColor = Color.FromArgb(30, 60, 76);
            KeyPreview = true;
            var layout = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 4 };
            layout.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            layout.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            layout.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            layout.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            layout.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            var bar = new FlowLayoutPanel {
                Dock = DockStyle.Fill, AutoSize = true, Padding = new Padding(14, 13, 4, 5)
            };
            bar.Controls.Add(ActionButton("打开文件…", delegate { Choose(); }));
            samples.DropDownStyle = ComboBoxStyle.DropDownList;
            samples.Width = 205;
            samples.Margin = new Padding(0, 6, 15, 0);
            samples.Items.Add("选择项目中的示例…");
#if READABLE
            if (Directory.Exists(showcase))
            {
                string[] files = Directory.GetFiles(showcase);
                Array.Sort(files, StringComparer.Ordinal);
                foreach (string file in files)
                {
                    string ext = Path.GetExtension(file).ToLowerInvariant();
                    if (ext == ".ns" || ext == ".nsp") samples.Items.Add(@"showcase\" + Path.GetFileName(file));
                }
            }
            if (Directory.Exists(readable))
            {
                string[] files = Directory.GetFiles(readable);
                Array.Sort(files, StringComparer.Ordinal);
                foreach (string file in files)
                {
                    string ext = Path.GetExtension(file).ToLowerInvariant();
                    if (ext == ".ns" || ext == ".nsp") samples.Items.Add(Path.GetFileName(file));
                }
            }
#endif
            if (Directory.Exists(examples))
            {
                var paths = Directory.GetFiles(examples, "*.nsb");
                Array.Sort(paths, StringComparer.Ordinal);
                foreach (string file in paths) samples.Items.Add(Path.GetFileName(file));
            }
            samples.SelectedIndex = 0;
            samples.Visible = samples.Items.Count > 1;
            samples.SelectionChangeCommitted += delegate {
                if (samples.SelectedIndex > 0) OpenPath(SamplePath(samples.SelectedItem.ToString()));
            };
            bar.Controls.Add(samples);
            expand.Text = "展开节点";
            expand.AutoSize = true;
            expand.Visible = false;
            expand.Margin = new Padding(0, 7, 15, 0);
            expand.CheckedChanged += delegate { ShowCode(); };
            bar.Controls.Add(expand);
            notes.Text = "中文说明";
            notes.AutoSize = true;
            notes.Checked = true;
            notes.Margin = new Padding(0, 7, 15, 0);
            notes.CheckedChanged += delegate { ShowCode(); };
            bar.Controls.Add(notes);
            copy = ActionButton("复制全部", delegate {
                try { Clipboard.SetText(code.Text); }
                catch (System.Runtime.InteropServices.ExternalException e) { Warn(e.Message); }
            });
            save = ActionButton("另存代码…", delegate { Export(); });
            copy.Enabled = save.Enabled = false;
            bar.Controls.Add(copy);
            bar.Controls.Add(save);
            layout.Controls.Add(bar, 0, 0);
            status.AutoSize = true;
            status.Text = "拖入文件，或按 Ctrl+O 打开。";
            status.Padding = new Padding(15, 4, 12, 13);
            layout.Controls.Add(status, 0, 1);
            code.Multiline = true;
            code.ReadOnly = true;
            code.WordWrap = false;
            code.ScrollBars = ScrollBars.Both;
            code.BorderStyle = BorderStyle.None;
            code.BackColor = Color.FromArgb(18, 39, 53);
            code.ForeColor = Color.FromArgb(222, 243, 246);
            code.Font = new Font("Consolas", 13);
            code.MaxLength = int.MaxValue;
            code.Dock = DockStyle.Fill;
            code.Margin = new Padding(0);
            var panel = new Panel { Dock = DockStyle.Fill, BackColor = code.BackColor,
                                    Margin = new Padding(0), Padding = new Padding(18, 16, 4, 5) };
            panel.Controls.Add(code);
            layout.Controls.Add(panel, 0, 2);
            layout.Controls.Add(new Label {
                AutoSize = true, Padding = new Padding(14, 10, 10, 10),
                Text = "只读查看，不执行程序　 · 　展开视图中 @ 指定入口，r 表示寄存器　 · 　Ctrl+S 另存"
            }, 0, 3);
            Controls.Add(layout);
            foreach (Control c in new Control[] { this, code })
            {
                c.AllowDrop = true;
                c.DragEnter += delegate(object sender, DragEventArgs e) {
                    e.Effect = e.Data.GetDataPresent(DataFormats.FileDrop) ? DragDropEffects.Copy : DragDropEffects.None;
                };
                c.DragDrop += delegate(object sender, DragEventArgs e) {
                    var files = e.Data.GetData(DataFormats.FileDrop) as string[];
                    if (files != null && files.Length == 1) OpenPath(files[0]);
                    else Warn("请一次拖入一个文件。");
                };
            }
            KeyDown += delegate(object sender, KeyEventArgs e) {
                if (e.Control && e.KeyCode == Keys.O) { e.SuppressKeyPress = true; Choose(); }
                if (e.Control && e.KeyCode == Keys.S) { e.SuppressKeyPress = true; Export(); }
                if (e.Control && e.KeyCode == Keys.A) { e.SuppressKeyPress = true; code.Focus(); code.SelectAll(); }
            };
            Shown += delegate {
                string demo = Path.Combine(examples, "06_factorial.nsb");
#if READABLE
                if (File.Exists(SamplePath(@"showcase\slope.nsp"))) demo = SamplePath(@"showcase\slope.nsp");
                else if (File.Exists(SamplePath(@"showcase\pipeline.nsp"))) demo = SamplePath(@"showcase\pipeline.nsp");
                else if (File.Exists(SamplePath("matrix.nsp"))) demo = SamplePath("matrix.nsp");
                else if (samples.Items.Count > 1) demo = SamplePath(samples.Items[1].ToString());
#endif
                if (startup != null) OpenPath(startup);
                else if (File.Exists(demo)) OpenPath(demo);
                else Choose();
            };
        }

        string SamplePath(string name)
        {
#if READABLE
            if (name.StartsWith(@"showcase\", StringComparison.Ordinal))
                return Path.Combine(showcase, Path.GetFileName(name));
            if (!name.EndsWith(".nsb", StringComparison.OrdinalIgnoreCase))
                return Path.Combine(readable, name);
#endif
            return Path.Combine(examples, name);
        }

        void Warn(string error)
        {
            MessageBox.Show(this, error, "NOESIS 代码查看器", MessageBoxButtons.OK, MessageBoxIcon.Warning);
        }

        void Choose()
        {
            using (var dialog = new OpenFileDialog()) {
                dialog.Filter = Filter;
                dialog.InitialDirectory = current == null ? examples : Path.GetDirectoryName(current);
                if (dialog.ShowDialog(this) == DialogResult.OK) OpenPath(dialog.FileName);
            }
        }

        bool SourceView
        {
            get { return listing.Source != null && (!expand.Checked || listing.Code == null); }
        }

        void ShowCode()
        {
            if (listing == null) return;
            notes.Visible = !SourceView;
            string text = Encoding.UTF8.GetString(listing.Export(expand.Checked, notes.Checked));
            if (text.Length > 0 && text[0] == '\uFEFF') text = text.Substring(1);
            // Normalize only the screen view. Source exports retain the exact original bytes.
            code.Text = text.Replace("\0", "␀").Replace("\r\n", "\n").Replace("\r", "\n").Replace("\n", "\r\n");
            code.Select(0, 0);
            code.ScrollToCaret();
            copy.Enabled = code.Text.Length != 0;
        }

        void OpenPath(string path)
        {
            try {
                path = Path.GetFullPath(path);
                Listing next = Reader.Open(path);
                current = path;
                listing = next;
                string name = Path.GetFileName(path);
                Text = name + "   ·   NOESIS 代码查看器";
                string kind = next.Source == null ? "NSB 1.0" : next.Code == null ? "NS 源码" : "NSP 1.0";
                string graph = next.Code == null ? "" : "     /     入口 " + next.Entry + "     /     " + next.Count + " 个节点";
                expand.Visible = next.Source != null && next.Code != null;
                expand.Checked = false;
                status.Text = name + "     /     " + kind + graph + "     /     " + next.Size + " 字节" +
                              (next.Source != null && next.Code != null ? "     /     未比对源码与展开结果" : "");
#if READABLE
                if (string.Equals(Path.GetDirectoryName(path), showcase, StringComparison.OrdinalIgnoreCase))
                    name = @"showcase\" + name;
#endif
                samples.SelectedIndex = string.Equals(path, SamplePath(name),
                    StringComparison.OrdinalIgnoreCase) ? Math.Max(0, samples.Items.IndexOf(name)) : 0;
                ShowCode();
                save.Enabled = true;
            }
            catch (Exception error) {
                samples.SelectedIndex = 0;
                Warn("无法打开 " + path + "\n\n" + error.Message +
                     (listing == null ? "" : "\n\n仍显示上一次读入的代码。"));
            }
        }

        void Export()
        {
            if (listing == null) return;
            using (var dialog = new SaveFileDialog()) {
                dialog.InitialDirectory = Path.GetDirectoryName(current);
                dialog.Filter = SourceView ? "NOESIS 原始源码 (*.ns)|*.ns|纯文本 (*.txt)|*.txt"
                                           : "纯文本 (*.txt)|*.txt|NOESIS 辅助代码 (*.nsa)|*.nsa";
                dialog.FileName = Path.GetFileNameWithoutExtension(current) + "-view";
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                string ext = Path.GetExtension(dialog.FileName).ToLowerInvariant();
                string suffix = SourceView ? ".ns" : ".nsa";
                if (ext != ".txt" && ext != suffix) { Warn("请使用 .txt 或 " + suffix + " 扩展名。"); return; }
                try {
                    byte[] bytes = listing.Export(expand.Checked, notes.Checked);
                    using (var f = new FileStream(dialog.FileName, FileMode.CreateNew, FileAccess.Write))
                        f.Write(bytes, 0, bytes.Length);
                }
                catch (IOException e) { Warn("请另选一个新文件名。\n" + e.Message); }
                catch (UnauthorizedAccessException e) { Warn(e.Message); }
            }
        }
    }
}
