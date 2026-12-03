# Read-only Windows 11 network inventory. No DNS queries, network probes,
# interface changes, firewall changes or elevation. Fail on query errors.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
try {
    $adapters = @(Get-NetAdapter -IncludeHidden -ErrorAction Stop | ForEach-Object {
        @{ index = [int]$_.ifIndex; state = [string]$_.Status }
    })
    $interfaces = @(Get-NetIPInterface -PolicyStore ActiveStore -ErrorAction Stop | ForEach-Object {
        @{ index = [int]$_.InterfaceIndex; family = [string]$_.AddressFamily;
           state = [string]$_.ConnectionState }
    })
    $addresses = @(Get-NetIPAddress -PolicyStore ActiveStore -ErrorAction Stop | ForEach-Object {
        @{ index = [int]$_.InterfaceIndex; family = [string]$_.AddressFamily;
           address = [string]$_.IPAddress }
    })
    $routes = @(Get-NetRoute -PolicyStore ActiveStore -ErrorAction Stop | ForEach-Object {
        @{ index = [int]$_.InterfaceIndex; family = [string]$_.AddressFamily;
           destination = [string]$_.DestinationPrefix; next_hop = [string]$_.NextHop }
    })
    @{ schema = 1; adapters = $adapters; interfaces = $interfaces;
       addresses = $addresses; routes = $routes } | ConvertTo-Json -Depth 5 -Compress
    exit 0
} catch {
    [Console]::Error.WriteLine('Windows network inventory failed.')
    exit 1
}
