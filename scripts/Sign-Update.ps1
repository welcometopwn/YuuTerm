param([switch]$Initialize, [string]$Installer)
$ErrorActionPreference = 'Stop'
$keyPath = Join-Path $env:LOCALAPPDATA 'YuuTermSigning/updates.dpapi'
$public = Join-Path $PSScriptRoot '../crates/yuuterm-desktop/update-key.hex'
$scope = [Security.Cryptography.DataProtectionScope]::CurrentUser
if ($Initialize) {
    if ((Test-Path $keyPath) -or (Test-Path $public)) { throw 'Refusing to overwrite an existing signing identity' }
    $pair = node -e "const c=require('node:crypto'),k=c.generateKeyPairSync('ed25519');console.log(JSON.stringify({secret:k.privateKey.export({format:'der',type:'pkcs8'}).toString('base64'),pub:k.publicKey.export({format:'der',type:'spki'}).subarray(-32).toString('hex')}))" | ConvertFrom-Json
    if (!$pair.secret -or $pair.pub.Length -ne 64) { throw 'Key generation failed' }
    $protected = [Security.Cryptography.ProtectedData]::Protect([Convert]::FromBase64String($pair.secret), $null, $scope)
    New-Item -ItemType Directory -Force (Split-Path $keyPath) | Out-Null
    [IO.File]::WriteAllBytes($keyPath, $protected)
    [IO.File]::WriteAllText($public, $pair.pub)
    return
}
if (!$Installer) { throw 'Specify a reviewed GitHub Actions installer' }
$secret = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($keyPath), $null, $scope)
[Convert]::ToBase64String($secret) | node "$PSScriptRoot/sign-update.mjs" $Installer
if ($LASTEXITCODE) { throw 'Signing failed' }
