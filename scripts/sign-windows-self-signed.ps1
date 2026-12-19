param(
    [Parameter(Mandatory = $true)]
    [string[]]$Files,
    [string]$Subject = "CN=LawKB Local Acceptance",
    [string]$CertificateThumbprint = "",
    [string]$CertificateOutputPath = "",
    [string]$SignToolPath = ""
)

$ErrorActionPreference = "Stop"

function Fail([string]$Message) {
    throw "self-signed signing failed: $Message"
}

function Get-CertificateSha256($Certificate) {
    $hash = [Security.Cryptography.SHA256]::Create()
    try {
        return ([BitConverter]::ToString($hash.ComputeHash($Certificate.RawData)) -replace "-", "").ToLowerInvariant()
    } finally {
        $hash.Dispose()
    }
}

function Resolve-SignTool([string]$Requested) {
    $candidates = @()
    if (-not [string]::IsNullOrWhiteSpace($Requested)) {
        $candidates += $Requested
    }
    if (-not [string]::IsNullOrWhiteSpace($env:SIGNTOOL_PATH)) {
        $candidates += $env:SIGNTOOL_PATH
    }
    $command = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($command) {
        $candidates += $command.Source
    }
    foreach ($root in @(
        "${env:ProgramFiles(x86)}\Windows Kits\10\bin",
        "$env:ProgramFiles\Windows Kits\10\bin"
    )) {
        if ($root -and (Test-Path -LiteralPath $root)) {
            $candidates += Get-ChildItem -LiteralPath $root -Filter signtool.exe -Recurse -ErrorAction SilentlyContinue |
                Sort-Object FullName -Descending |
                Select-Object -ExpandProperty FullName
        }
    }
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }
    Fail "signtool.exe was not found; install Microsoft.Windows.SDK.BuildTools or pass -SignToolPath"
}

$signTool = Resolve-SignTool $SignToolPath

$certificate = $null
if (-not [string]::IsNullOrWhiteSpace($CertificateThumbprint)) {
    $normalizedThumbprint = ($CertificateThumbprint -replace "\s", "").ToUpperInvariant()
    $certificate = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert -ErrorAction SilentlyContinue |
        Where-Object {
            $_.Thumbprint -eq $normalizedThumbprint -and
            $_.HasPrivateKey -and
            $_.NotAfter.ToUniversalTime() -gt [DateTime]::UtcNow
        } |
        Select-Object -First 1
    if (-not $certificate) {
        Fail "code-signing certificate $CertificateThumbprint was not found in CurrentUser\My with a usable private key"
    }
} else {
    $certificate = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert -ErrorAction SilentlyContinue |
        Where-Object {
            $_.Subject -eq $Subject -and
            $_.HasPrivateKey -and
            $_.NotAfter.ToUniversalTime() -gt [DateTime]::UtcNow.AddDays(30)
        } |
        Sort-Object NotAfter -Descending |
        Select-Object -First 1
    if (-not $certificate) {
        $certificate = New-SelfSignedCertificate `
            -Type CodeSigningCert `
            -Subject $Subject `
            -FriendlyName "LawKB local acceptance code signing" `
            -CertStoreLocation "Cert:\CurrentUser\My" `
            -KeyAlgorithm RSA `
            -KeyLength 3072 `
            -HashAlgorithm SHA256 `
            -KeyExportPolicy NonExportable `
            -NotAfter ([DateTime]::UtcNow.AddYears(2))
    }
}

if (-not $certificate -or -not $certificate.HasPrivateKey) {
    Fail "a code-signing certificate with a private key is required"
}

$signedFiles = @()
foreach ($file in $Files) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
        Fail "file to sign is missing: $file"
    }
    $full = (Resolve-Path -LiteralPath $file).Path
    $signOutput = & $signTool sign /fd sha256 /sha1 $certificate.Thumbprint /v $full 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0) {
        Fail "signtool.exe failed for $full with exit code $LASTEXITCODE`n$signOutput"
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $full
    if (-not $signature.SignerCertificate -or
        $signature.SignerCertificate.Thumbprint -ne $certificate.Thumbprint) {
        Fail "signature verification did not identify the selected certificate: $full"
    }
    if ($signature.SignatureType -ne "Authenticode" -or
        $signature.Status -notin @("Valid", "UnknownError")) {
        Fail "signature verification failed for $full with status $($signature.Status)"
    }
    $signedFiles += [ordered]@{
        path = $full
        sha256 = (Get-FileHash -LiteralPath $full -Algorithm SHA256).Hash.ToLowerInvariant()
        signature_status = [string]$signature.Status
        signer_thumbprint = [string]$signature.SignerCertificate.Thumbprint
    }
}

$certificatePath = ""
if (-not [string]::IsNullOrWhiteSpace($CertificateOutputPath)) {
    $target = [IO.Path]::GetFullPath($CertificateOutputPath)
    $parent = Split-Path -Parent $target
    if ($parent -and -not (Test-Path -LiteralPath $parent)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    Export-Certificate -Cert $certificate -FilePath $target -Type CERT -Force | Out-Null
    $certificatePath = (Resolve-Path -LiteralPath $target).Path
}

[ordered]@{
    mode = "self-signed"
    subject = [string]$certificate.Subject
    thumbprint = [string]$certificate.Thumbprint
    certificate_sha256 = Get-CertificateSha256 $certificate
    not_before = $certificate.NotBefore.ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    not_after = $certificate.NotAfter.ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    certificate_path = $certificatePath
    full_chain_trusted = $false
    timestamped = $false
    files = $signedFiles
}
