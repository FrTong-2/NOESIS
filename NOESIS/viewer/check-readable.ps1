# Exercise the shipped viewer's decoders and exact export without opening a window.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$binary = Join-Path $root 'nsread.exe'
$assembly = [Reflection.Assembly]::Load([IO.File]::ReadAllBytes($binary))
$reader = $assembly.GetType('NoesisViewer.Reader', $true)
$flags = [Reflection.BindingFlags]::NonPublic -bor [Reflection.BindingFlags]::Static
$open = $assembly.GetType('NoesisViewer.Readable', $true).GetMethod('Open', $flags)
$files = @(foreach ($folder in @('readable', 'showcase')) {
    Get-ChildItem -LiteralPath (Join-Path $root $folder) -Filter '*.ns'
})
if ($files.Count -eq 0) { throw 'Missing sample sources' }
foreach ($file in $files) {
    $archive = [IO.Path]::ChangeExtension($file.FullName, '.nsp')
    $listing = $reader::Open([IO.Path]::ChangeExtension($file.FullName, '.nsb'))
    $source = $open.Invoke($null, @($file.FullName, $false))
    $package = $open.Invoke($null, @($archive, $true))
    foreach ($item in @($source, $package)) {
        if (![Linq.Enumerable]::SequenceEqual($item.Export($false, $false), [IO.File]::ReadAllBytes($file.FullName))) {
            throw "Source export mismatch in $file"
        }
    }
    if ($listing.Code -cne $package.Code -or $listing.Explained -cne $package.Explained) {
        throw "Node display mismatch in $archive"
    }
}
Write-Output "$($files.Count) source/archive/binary triples verified with nsread.exe"
