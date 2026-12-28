$scheduler = New-Object -ComObject Schedule.Service
$scheduler.Connect()
$folder = $scheduler.GetFolder('\')
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$source = 'Harbor.Backup.v1.' + $sid
function Test-HarborTask($task) {
    if ($task.Name -cnotmatch '^harbor-backup-[a-f0-9]{32}$') { return $false }
    $def = $task.Definition
    return ($def.RegistrationInfo.Source -ceq $source -and $def.Principal.LogonType -eq 3 -and $def.Principal.RunLevel -eq 0)
}
if ($r.op -eq 'list') {
    $items = @(foreach ($task in $folder.GetTasks(0)) {
        if (Test-HarborTask $task) {
            $d = $task.Definition
            [pscustomobject]@{
                name=$task.Name
                description=$d.RegistrationInfo.Description
                calendar=([string]$d.Triggers.Item(1).StartBoundary).Substring(11,5)
                active=[bool]$task.Enabled
                last_result=[int]$task.LastTaskResult
            }
        }
    })
    return ,$items
}
$old = $folder.GetTasks(1) | Where-Object { $_.Name -eq $r.name }
if ($old -and !(Test-HarborTask $old)) { throw 'Tato uloha nepatri Harboru nebo aktualnimu uzivateli.' }
if ($r.op -eq 'remove') {
    if (!$old) { throw 'Uloha nebyla nalezena.' }
    $folder.DeleteTask($r.name,0)
    return $true
}
if ($r.op -ne 'install') { throw 'Unknown operation' }
$d = $scheduler.NewTask(0)
$d.RegistrationInfo.Source = $source
$d.RegistrationInfo.Description = $r.description
$d.Principal.UserId = $sid
$d.Principal.LogonType = 3
$d.Principal.RunLevel = 0
$d.Settings.StartWhenAvailable = $true
$d.Settings.DisallowStartIfOnBatteries = $false
$d.Settings.StopIfGoingOnBatteries = $false
$d.Settings.MultipleInstances = 2
$d.Settings.ExecutionTimeLimit = 'PT24H'
$trigger = $d.Triggers.Create(2)
$at = [DateTime]::Today.Add([TimeSpan]::ParseExact($r.time,'hh\:mm',[Globalization.CultureInfo]::InvariantCulture))
if ($at -le [DateTime]::Now) { $at = $at.AddDays(1) }
$trigger.StartBoundary = $at.ToString('yyyy-MM-ddTHH:mm:ss',[Globalization.CultureInfo]::InvariantCulture)
$trigger.DaysInterval = 1
$action = $d.Actions.Create(0)
$action.Path = $r.binary
$action.Arguments = $r.arguments
$action.WorkingDirectory = [IO.Path]::GetDirectoryName($r.binary)
$flags = if ($old) { 4 } else { 2 }
$null = $folder.RegisterTaskDefinition($r.name,$d,$flags,$sid,$null,3)
return $true
