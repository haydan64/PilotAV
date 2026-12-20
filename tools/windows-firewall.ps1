# Run on the Show Engine PC. Default is a read-only check.
# -Apply stages one inbound rule. -Remove deletes only that rule.
[CmdletBinding(SupportsShouldProcess, DefaultParameterSetName = 'Check')]
param(
    [Parameter(Mandatory, ParameterSetName = 'Apply')]
    [switch]$Apply,
    [Parameter(Mandatory, ParameterSetName = 'Remove')]
    [switch]$Remove,
    [string]$Config
)

$ErrorActionPreference = 'Stop'
$ruleName = 'PilotAV-ShowEngine-Web-Private-v1'
$displayName = 'PilotAV Show Engine web (AV subnet only)'
$store = 'PersistentStore'
$existing = Get-NetFirewallRule -PolicyStore $store -Name $ruleName -ErrorAction SilentlyContinue
if ($existing -and $existing.DisplayName -ne $displayName) {
    throw "Another rule uses $ruleName. No changes made."
}

function Assert-PilotAVAdministrator {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Run PowerShell as Administrator to apply or remove the rule.'
    }
}

if ($Remove) {
    if (-not $existing) {
        Write-Output 'PilotAV web rule is already absent.'
    } elseif ($PSCmdlet.ShouldProcess($ruleName, 'Remove PilotAV web rule')) {
        Assert-PilotAVAdministrator
        Remove-NetFirewallRule -PolicyStore $store -Name $ruleName
        Write-Output 'PilotAV web rule removed.'
    }
    return
}

if (-not $Config) {
    $Config = Join-Path $PSScriptRoot '..\pilotav-data\network.json'
}
$settings = Get-Content -LiteralPath $Config -Raw -Encoding UTF8 | ConvertFrom-Json
$endpoint = if ($env:PILOTAV_BIND) { $env:PILOTAV_BIND } else { $settings.bind }
if ($endpoint -notmatch '^([0-9.]+):([0-9]+)$') {
    throw 'Configure the web listener with a specific IPv4 address and port.'
}
$ip = [IPAddress]::Parse($Matches[1])
$port = [uint16]$Matches[2]
$local = $ip.IPAddressToString
$adapter = @(Get-NetIPAddress -AddressFamily IPv4 -IPAddress $local -AddressState Preferred)
if ($adapter.Count -ne 1 -or $adapter[0].PrefixLength -lt 1 -or [IPAddress]::IsLoopback($ip)) {
    throw 'Expected one AV adapter with a specific non-loopback address and subnet.'
}
$adapter = $adapter[0]
$profile = Get-NetConnectionProfile -InterfaceIndex $adapter.InterfaceIndex
if ($profile.NetworkCategory -ne 'Private') {
    throw 'The web adapter is not Private. No firewall or profile changes made.'
}

# Match only the directly attached IPv4 subnet of the web adapter.
$prefix = $adapter.PrefixLength
$bytes = $ip.GetAddressBytes()
for ($i = 0; $i -lt 4; $i++) {
    $bits = [Math]::Min(8, [Math]::Max(0, [int]$prefix - 8 * $i))
    $bytes[$i] = $bytes[$i] -band (255 -shl (8 - $bits))
}
$subnet = ($bytes -join '.') + '/' + $prefix
$listener = @(Get-NetTCPConnection -State Listen -LocalAddress $local -LocalPort $port)
if ($listener.Count -ne 1) { throw 'Start the configured PilotAV Show Engine first.' }
$program = (Get-Process -Id $listener[0].OwningProcess).Path
if (-not $program -or (Split-Path -Leaf $program) -ne 'pilotav-show.exe') {
    throw 'The configured listener does not belong to pilotav-show.exe.'
}

$policy = Get-NetFirewallProfile -PolicyStore ActiveStore -Name Private
[PSCustomObject]@{
    WebListener = $endpoint
    Program = $program
    Adapter = $adapter.InterfaceAlias
    AllowedClientSubnet = $subnet
    PrivateFirewallEnabled = $policy.Enabled
    RuleExists = [bool]$existing
}
if ($policy.Enabled -eq 'False') {
    Write-Warning 'Private firewall is off. This rule will only be enforced if that profile is enabled.'
}
if (-not $Apply) { return }

$rule = @{
    Name = $ruleName
    PolicyStore = $store
    Direction = 'Inbound'
    Action = 'Allow'
    Enabled = 'True'
    Profile = 'Private'
    Program = $program
    InterfaceAlias = [WildcardPattern]::Escape($adapter.InterfaceAlias)
    Protocol = 'TCP'
    LocalAddress = $local
    LocalPort = $port
    RemoteAddress = $subnet
    EdgeTraversalPolicy = 'Block'
}
if ($PSCmdlet.ShouldProcess("$program on $endpoint from $subnet", 'Create or update Private TCP allow rule')) {
    Assert-PilotAVAdministrator
    if ($existing) {
        Set-NetFirewallRule @rule
    } else {
        New-NetFirewallRule @rule -DisplayName $displayName | Out-Null
    }
    Get-NetFirewallRule -Name $ruleName -PolicyStore $store |
        Select-Object DisplayName, Enabled, Profile, Direction, Action
}
