$ErrorActionPreference = 'Stop'
$root = Join-Path (Split-Path $PSScriptRoot -Parent) ('target/signing-' + [guid]::NewGuid())
$original = $env:LOCALAPPDATA
try {
    $env:LOCALAPPDATA = $root
    New-Item -ItemType Directory -Path "$root/scripts","$root/crates/yuuterm-desktop" | Out-Null
    Copy-Item "$PSScriptRoot/Sign-Update.ps1","$PSScriptRoot/sign-update.mjs" "$root/scripts"
    & "$root/scripts/Sign-Update.ps1" -Initialize
    $file = "$root/YuuTerm-1.2.3-x64-setup.exe"
    [IO.File]::WriteAllText($file, 'fixture')
    & "$root/scripts/Sign-Update.ps1" -Installer $file
    @'
const fs = require("node:fs"), c = require("node:crypto");
const file = process.argv[2];
const key = c.createPublicKey({
  key: {kty:"OKP",crv:"Ed25519",x:Buffer.from(fs.readFileSync(process.argv[3],"utf8"),"hex").toString("base64url")},
  format:"jwk"
});
const sig = fs.readFileSync(file+".sig");
const check = data => c.verify(null, Buffer.concat([
  Buffer.from("YuuTerm-1.2.3-x64-setup.exe\n"),
  c.createHash("sha256").update(data).digest()
]),key,sig);
if (!check(fs.readFileSync(file)) || check("altered")) process.exit(1);
'@ | node - $file "$root/crates/yuuterm-desktop/update-key.hex"
    if ($LASTEXITCODE) { throw 'Signature verification failed' }
    Write-Output 'Signing and tamper checks passed'
} finally {
    $env:LOCALAPPDATA = $original
    foreach ($name in @('YuuTermSigning/updates.dpapi','YuuTerm-1.2.3-x64-setup.exe','YuuTerm-1.2.3-x64-setup.exe.sig')) {
        $path = Join-Path $root $name
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    }
}
