$ErrorActionPreference = 'Stop'
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
Push-Location $PSScriptRoot
try {
    & $compiler /nologo /codepage:65001 /optimize+ /target:winexe /define:READABLE /out:..\nsread.exe /reference:System.Numerics.dll /reference:System.Windows.Forms.dll /reference:System.Drawing.dll '/resource:..\noesis\isa.tsv,isa.tsv' '/resource:help.txt,help.txt' Reader.cs Readable.cs Viewer.cs
    if ($LASTEXITCODE -ne 0) { throw 'Failed to build nsread.exe' }
} finally {
    Pop-Location
}
