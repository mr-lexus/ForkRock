# Run in a Windows console, outside any other full-screen terminal application.
param(
    [string] $Program = 'forkrock.exe',
    [Parameter(ValueFromRemainingArguments)] [string[]] $ForkRockArguments
)
$ErrorActionPreference = 'Stop'
if ([Console]::IsInputRedirected -or [Console]::IsOutputRedirected) {
    throw 'Interactive Windows console required.'
}
$exe = (Get-Command -Name $Program -CommandType Application -ErrorAction Stop).Source
if (-not ('ForkRockConsole' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
public static class ForkRockConsole {
    [DllImport("kernel32.dll")] static extern IntPtr GetStdHandle(int id);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool GetConsoleMode(IntPtr handle, out uint flags);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool SetConsoleMode(IntPtr handle, uint flags);
    public static uint Read(int id) {
        uint flags;
        if (!GetConsoleMode(GetStdHandle(id), out flags)) throw new Win32Exception();
        return flags;
    }
    public static void Restore(int id, uint flags) {
        if (!SetConsoleMode(GetStdHandle(id), flags)) throw new Win32Exception();
    }
}
'@
}
$inputMode = [ForkRockConsole]::Read(-10)
$outputMode = [ForkRockConsole]::Read(-11)
$left = [Console]::CursorLeft
$top = [Console]::CursorTop
$visible = [Console]::CursorVisible
$size = [Console]::CursorSize
$exitCode = 1
try {
    & $exe @ForkRockArguments
    $exitCode = $LASTEXITCODE
}
finally {
    try {
        if ($exitCode -ne 0 -or [ForkRockConsole]::Read(-10) -ne $inputMode) {
            # Enable processed output and VT only for the restoration sequence.
            [ForkRockConsole]::Restore(-11, ($outputMode -bor 5))
            $e = [char]27
            [Console]::Write("$e[?1000l$e[?1002l$e[?1003l$e[?1006l$e[?1004l$e[?2004l$e[?1049l")
            [Console]::SetCursorPosition([Math]::Min($left, [Console]::BufferWidth - 1),
                                         [Math]::Min($top, [Console]::BufferHeight - 1))
        }
        [Console]::CursorSize = $size
        [Console]::CursorVisible = $visible
    }
    finally {
        try { [ForkRockConsole]::Restore(-10, $inputMode) }
        finally { [ForkRockConsole]::Restore(-11, $outputMode) }
    }
}
exit $exitCode
