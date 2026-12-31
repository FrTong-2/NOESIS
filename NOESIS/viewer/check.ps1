# Run with PowerShell 7. Inspect the compiled viewer without executing guest programs.
param([switch]$ExportText)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $assembly = [Reflection.Assembly]::Load([IO.File]::ReadAllBytes((Resolve-Path -LiteralPath .\nsview.exe)))
    $reader = $assembly.GetType('NoesisViewer.Reader', $true)
    $cases = Get-Content -Encoding UTF8 -Raw -LiteralPath .\examples\cases.json | ConvertFrom-Json -AsHashtable
    $pages = [Collections.Generic.List[string]]::new()
    $rows = foreach ($dir in @('examples', 'benchmarks\corpus')) {
        foreach ($file in Get-ChildItem -LiteralPath $dir -Filter '*.nsb' | Sort-Object Name) {
            $listing = $reader::Open($file.FullName)
            if ($dir -eq 'examples' -and $cases.Contains($file.BaseName)) {
                $title = $cases[$file.BaseName].title
                $pages.Add("【$($file.BaseName)】 $title" + [Environment]::NewLine + $listing.Explained)
            }
            [pscustomobject]@{path = $file.FullName; code = $listing.Code; notes = $listing.Explained}
        }
    }
    $env:PYTHONUTF8 = '1'
    $OutputEncoding = [Text.UTF8Encoding]::new($false)
    $verify = @'
import json, sys
from pathlib import Path
from noesis import decode, encode
from noesis.asm import assemble, dump
rows = json.load(sys.stdin)
for row in rows:
    path = Path(row['path'])
    raw = path.read_bytes()
    if row['code'] != dump(decode(raw)) or encode(assemble(row['notes'])) != raw:
        raise ValueError(path)
print(len(rows), 'NSB files matched nsdump and round-tripped with notes')
'@
    $rows | ConvertTo-Json -Depth 3 -AsArray -Compress | py -c $verify
    if ($LASTEXITCODE -ne 0) { throw 'Viewer validation failed' }
    if ($ExportText) {
        if ($pages.Count -ne $cases.Count) { throw 'Missing examples' }
        $header = "NOESIS · 20 个示例的可读代码`n`n@ 指定入口节点。每行依次是节点编号、指令和参数。`n# 后为查看器生成的说明，r0 表示寄存器 0，转到 #3 表示接着执行节点 3。`n按 Ctrl+F 搜索文件名或算法名称。`n"
        $text = ($header + "`n" + ($pages -join "`n")).Replace("`r`n", "`n").Replace("`n", "`r`n")
        [IO.File]::WriteAllText((Join-Path $PWD '示例代码.txt'), $text, [Text.UTF8Encoding]::new($true))
    }
}
finally {
    Pop-Location
}
