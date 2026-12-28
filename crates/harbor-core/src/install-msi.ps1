$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$path = $env:HARBOR_STAGED_MSI
$env:HARBOR_STAGED_MSI = $null
try {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = [IO.Path]::Combine([Environment]::SystemDirectory, 'msiexec.exe')
    $info.Arguments = '/i "' + $path + '" /norestart'
    $info.UseShellExecute = $false
    $wizard = [Diagnostics.Process]::Start($info)
} catch {
    [Console]::Out.WriteLine($_.Exception.Message)
    exit 1
}
[Console]::Out.WriteLine('started')
$wizard.WaitForExit()
# Windows Installer or the antivirus scanner may still have the file open.
# Never enumerate TEMP or recursively remove a directory.
for ($attempt = 0; $attempt -lt 30; $attempt++) {
    try {
        [IO.File]::Delete($path)
        [IO.Directory]::Delete([IO.Path]::GetDirectoryName($path), $false)
        exit 0
    } catch {
        Start-Sleep -Seconds 1
    }
}
exit 1
