if ($r.op -eq 'events') {
    $query = [Diagnostics.Eventing.Reader.EventLogQuery]::new('Application',
        [Diagnostics.Eventing.Reader.PathType]::LogName,
        ('*[System[Provider[@Name=''{0}'' or @Name=''MariaDB'' or @Name=''MySQL'']]]' -f $r.name))
    $query.ReverseDirection = $true
    $reader = [Diagnostics.Eventing.Reader.EventLogReader]::new($query)
    try {
        $items = @(for ($i=0; $i -lt $r.count; $i++) {
            $event = $reader.ReadEvent()
            if (!$event) { break }
            try {
                $message = $event.FormatDescription()
                if (!$message) { $message = $event.Properties.Value -join ' ' }
                '{0:s} [{1}] {2} {3}' -f $event.TimeCreated,$event.LevelDisplayName,$event.ProviderName,$message
            } finally { $event.Dispose() }
        })
        [array]::Reverse($items)
        return ,$items
    } finally { $reader.Dispose() }
}
$svc = Get-Service -Name $r.name -ErrorAction Stop
if ($r.op -eq 'status') {
    $info = Get-CimInstance -ClassName Win32_Service -Filter ('Name=''{0}''' -f $r.name) -ErrorAction SilentlyContinue
    $since = ''
    if ($info.ProcessId) {
        $process = Get-Process -Id $info.ProcessId -ErrorAction SilentlyContinue
        if ($process.StartTime) { $since = $process.StartTime.ToString('s') }
    }
    return @{description=$svc.DisplayName; state=[string]$svc.Status; pid=[long]$info.ProcessId; enabled=[string]$svc.StartType; since=$since}
}
function Wait-HarborService($target) {
    for ($minute = 1; ; $minute++) {
        try {
            $svc.WaitForStatus($target, [TimeSpan]::FromMinutes(1))
            return
        } catch {
            if ($_.Exception.GetBaseException() -isnot [System.ServiceProcess.TimeoutException]) { throw }
            $svc.Refresh()
            if ($svc.Status -eq $target) { return }
            # A large buffer pool can keep MariaDB flushing well past a minute.
            if ($r.op -eq 'restart' -and $target -eq 'Stopped' -and
                $svc.Status -eq 'StopPending' -and $minute -lt 15) { continue }
            $message = "Vypršel čas čekání na stav $target služby $($r.name). Aktuální stav je $($svc.Status)."
            if ($r.op -eq 'restart' -and $target -eq 'Stopped') {
                $message += ' Po zastavení službu spusťte ručně.'
            }
            throw $message
        }
    }
}
try {
    if (($r.op -in 'stop','restart') -and $svc.Status -ne 'Stopped') {
        if ($svc.Status -ne 'StopPending') { $svc.Stop() }
        Wait-HarborService 'Stopped'
    }
    if (($r.op -in 'start','restart') -and $svc.Status -ne 'Running') {
        if ($svc.Status -ne 'StartPending') { $svc.Start() }
        Wait-HarborService 'Running'
    }
} catch {
    $cause = $_.Exception.GetBaseException()
    if ($cause -is [UnauthorizedAccessException] -or
        ($cause -is [ComponentModel.Win32Exception] -and $cause.NativeErrorCode -eq 5)) {
        throw "Ověřte oprávnění k ovládání služby $($r.name). $($cause.Message)"
    }
    throw
}
return $true
