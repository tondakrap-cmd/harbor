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
$timeout = [TimeSpan]::FromSeconds(60)
if (($r.op -in 'stop','restart') -and $svc.Status -ne 'Stopped') {
    $svc.Stop()
    $svc.WaitForStatus('Stopped',$timeout)
}
if (($r.op -in 'start','restart') -and $svc.Status -ne 'Running') {
    $svc.Start()
    $svc.WaitForStatus('Running',$timeout)
}
return $true
