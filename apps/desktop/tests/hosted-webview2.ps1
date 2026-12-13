# Ephemeral Windows Actions images only. Never enroll an owner's computer.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows' -or $env:RUNNER_ARCH -ne 'X64') {
    throw 'This provisioning step is exclusive to a hosted Windows x64 Actions runner.'
}

function Find-VssHostedWebView {
    $places = @(${env:ProgramFiles(x86)}, $env:ProgramFiles, $env:LOCALAPPDATA)
    foreach ($place in $places) {
        if (!$place) { continue }
        $base = Join-Path $place 'Microsoft\EdgeWebView\Application'
        if (!(Test-Path -LiteralPath $base -PathType Container)) { continue }
        foreach ($version in Get-ChildItem -LiteralPath $base -Directory) {
            $file = Join-Path $version.FullName 'msedgewebview2.exe'
            if ($version.Name -match '^[0-9]+(?:\.[0-9]+){3}$' -and
                (Test-Path -LiteralPath $file -PathType Leaf)) {
                return $version.Name
            }
        }
    }
}

$runtime = Find-VssHostedWebView
if (!$runtime) {
    Write-Host 'No Evergreen WebView2 Runtime on this disposable runner. Fetching the Microsoft bootstrapper.'
    $folder = New-Item -Path (Join-Path $env:RUNNER_TEMP ('vss-webview-' + [guid]::NewGuid())) -ItemType Directory
    $setup = Join-Path $folder.FullName 'MicrosoftEdgeWebview2Setup.exe'
    Invoke-WebRequest -Uri 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $setup -TimeoutSec 90 -MaximumRedirection 5
    $signature = Get-AuthenticodeSignature -LiteralPath $setup
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.GetNameInfo(
        [Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false) -ne 'Microsoft Corporation') {
        throw 'Microsoft WebView2 bootstrapper signature verification failed.'
    }
    Write-Host ('Microsoft-signed WebView2 bootstrapper SHA-256 ' + (Get-FileHash -Algorithm SHA256 -LiteralPath $setup).Hash)
    $installed = Start-Process -FilePath $setup -WorkingDirectory $folder.FullName -ArgumentList '/silent','/install' -PassThru -Wait
    if ($installed.ExitCode -ne 0) { throw "Microsoft WebView2 installation failed ($($installed.ExitCode))." }
    $runtime = Find-VssHostedWebView
    if (!$runtime) { throw 'The WebView2 Runtime was not found after setup.' }
}
Write-Host "Evergreen WebView2 Runtime $runtime present. The EXE must still pass its live IPC and ownership checks."
