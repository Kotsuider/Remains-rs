#Requires -Version 7.0
param(
    [switch]$PipVisual,
    [switch]$Options,
    [switch]$Lighting,
    [switch]$Camera,
    [switch]$Integration,
    [switch]$Level0,
    [switch]$Level1,
    [string]$Game = $env:REMAINS_GAME,
    [string]$FFDec = "$PSScriptRoot/../extracted/ffdec/ffdec-cli.jar"
)
$ErrorActionPreference = 'Stop'
if (([int][bool]$Level0 + [int][bool]$Level1 + [int][bool]$Integration + [int][bool]$Lighting + [int][bool]$Camera + [int][bool]$Options) -gt 1) {throw 'Choose one level'}
if ($PipVisual -and ($Options -or $Integration -or $Level0 -or $Level1 -or $Camera -or $Lighting)) {throw 'Choose one probe'}
$Game = (Resolve-Path -LiteralPath $Game).Path
$work = Join-Path $PSScriptRoot "../extracted/trace-$([guid]::NewGuid().ToString('N'))"
$air = (New-Item -ItemType Directory -Path "$work/air" -Force).FullName
$patch = (New-Item -ItemType Directory -Path "$work/patch").FullName
$swf = Join-Path $Game 'pfe.swf'
Copy-Item -LiteralPath "$Game/Rooms" -Destination $air -Recurse
Copy-Item -Path "$Game/*.xml","$Game/texture*.swf","$Game/sound*.swf","$Game/sprite*.swf" -Destination $air
# A fresh application ID and SWF path isolate SharedObject slots.
[xml]$xml = Get-Content -Raw -LiteralPath "$Game/application.xml"
$xml.application.id = "local.MotionProbe$([guid]::NewGuid().ToString('N'))"
$xml.application.initialWindow.content = 'probe.swf'
$xml.application.initialWindow.visible = 'false'
$xml.Save("$air/application.xml")
& java -jar $FFDec -selectclass MainFE -export script "$work/base" $swf
if ($LASTEXITCODE) {throw 'MainFE export failed'}
$source = Get-Content -Raw -LiteralPath "$work/base/scripts/MainFE.as"
$hook = 'this.mainMenu = new MainMenu(this);'
if (!$source.Contains($hook)) {throw 'Unsupported MainFE'}
$source = $source.Replace($hook, "$hook addEventListener(Event.ENTER_FRAME, probe);")
if ($Level0 -or $Level1 -or $Integration -or $Lighting -or $Camera -or $Options -or $PipVisual) {
    $source = $source.Replace('import fe.*;', 'import fe.*; import fe.loc.*; import fe.inter.*; import fe.serv.*; import fe.graph.*; import fe.weapon.*; import fe.rooms.*; import fe.unit.*;')
    if ($PipVisual) {
        [xml]$lang = Get-Content -Raw -LiteralPath "$air/lang.xml"
        $lang.all.default = 'ru'
        $lang.Save("$air/lang.xml")
        $method = Get-Content -Raw -LiteralPath "$PSScriptRoot/pip_visual.as.in"
        Write-Host "Capture $work"
    } elseif ($Options) {
        $xmlText = (Get-Content -Raw -LiteralPath "$PSScriptRoot/../crates/remains-client/src/menu_air.xml").Trim()
        $method = (Get-Content -Raw -LiteralPath "$PSScriptRoot/options.as.in").Replace('MENU_TEST_XML',$xmlText)
    } elseif ($Lighting) {
        $method = Get-Content -Raw -LiteralPath "$PSScriptRoot/lighting.as.in"
    } elseif ($Camera) {
        $method = Get-Content -Raw -LiteralPath "$PSScriptRoot/camera.as.in"
    } elseif ($Integration) {
        $method = Get-Content -Raw -LiteralPath "$PSScriptRoot/integration.as.in"
    } elseif ($Level1) {
        $method = Get-Content -Raw -LiteralPath "$PSScriptRoot/level1.as.in"
    } else {
        $cases = (Get-Content -LiteralPath "$PSScriptRoot/level0.xml") -join ''
        $method = (Get-Content -Raw -LiteralPath "$PSScriptRoot/level0.as.in").Replace('LEVEL_ZERO_CASES', $cases)
    }
} else {
    $method = Get-Content -Raw -LiteralPath "$PSScriptRoot/probe.as.in"
}
$source.Insert($source.LastIndexOf('   }'), $method) | Set-Content "$patch/MainFE.as"
& java -jar $FFDec -importScript $swf "$air/probe.swf" $patch
if ($LASTEXITCODE) {throw 'MainFE import failed'}
$log = "$work/air.log"
$p = Start-Process -FilePath "$Game/adl64.exe" -WorkingDirectory $air -ArgumentList "-runtime `"$Game\runtimes\air\win64`" application.xml" -WindowStyle Hidden -PassThru -RedirectStandardOutput "$work/stdout.log" -RedirectStandardError $log
try {
    for ($i=0; $i -lt 240 -and !$p.HasExited; $i++) {
        Start-Sleep -Milliseconds 500
        if ((Get-Content $log -Tail 6) -contains 'DONE') {break}
    }
} finally {
    if (!$p.HasExited) {$p.Kill()}
    $p.WaitForExit()
}
$lines = Get-Content $log
if ($Lighting) {
    Write-Host "AIR log $log"
    $lines -match '^(ROOM |FOG |ERROR)' | Write-Host
    $expected = 'FOG 0 0 100 0','FOG 0 10 100 0','FOG 0 50 100 0','FOG 1 0 100 0','FOG 1 10 75 63','FOG 1 50 0 255'
    if ($lines -notcontains 'DONE' -or (($lines -match '^FOG ') -join ',') -cne ($expected -join ',')) {throw "Unexpected visibility. See $log"}
    return
}
if ($PipVisual) {
    $lines -match '^(PAGE |AUTO |ERROR|HIT |DROP |TAKEN |RETURN |RECHECK )' | Write-Host
    if ($lines -match '^(ERROR|\w*Error:)' -or $lines -notcontains 'DONE' -or @($lines -match '^PAGE ').Count -ne 4) {throw "Incomplete capture. See $log"}
    foreach($expected in 'AUTO weapon false a true','AUTO weapon true a true','RETURN 1 2','DROP r32 1 true false false true','RECHECK true','TAKEN true'){
        if($lines -cnotcontains $expected){throw "Missing $expected in $log"}
    }
    return
}
if ($Options) {
    Write-Host "AIR log $log"
    $lines -match '^(PAGES |OPT |MENU |ERROR)' | Write-Host
    $menu = Get-Content -LiteralPath "$PSScriptRoot/../crates/remains-client/src/menu_air.txt"
    if ((($lines -match '^MENU ') -join "`n") -cne ($menu -join "`n")) {throw "Menu differs from fixture. See $log"}
    $pages = Get-Content -LiteralPath "$PSScriptRoot/../crates/remains-client/src/pages_air.txt"
    if ((($lines -match '^PAGES ') -join '') -cne $pages) {throw "Pages differ from fixture. See $log"}
    if ($lines -match '^(ERROR|\w*Error:)' -or $lines -notcontains 'DONE' -or @($lines -match '^OPT ').Count -ne 16) {throw "Incomplete capture. See $log"}
    $expected = Get-Content -LiteralPath "$PSScriptRoot/../crates/remains-logic/src/native/options_air.txt"
    if ((($lines -match '^OPT ') -join "`n") -cne ($expected -join "`n")) {throw "Options differ from fixture. See $log"}
    return
}
if ($Camera) {
    Write-Host "AIR log $log"
    $lines -match '^(CAM |ERROR)' | Write-Host
    if ($lines -match '^(ERROR|\w*Error:)' -or $lines -notcontains 'DONE' -or @($lines -match '^CAM ').Count -ne 12) {throw "Incomplete capture. See $log"}
    $expected = Get-Content -LiteralPath "$PSScriptRoot/../crates/remains-logic/src/native/camera_air.txt"
    if ((($lines -match '^CAM ') -join "`n") -cne ($expected -join "`n")) { throw "Camera trace differs from fixture. See $log" }
    Get-FileHash $swf,"$PSScriptRoot/camera.as.in",$log | ConvertTo-Json | Set-Content "$work/hashes.json"
    return
}
if ($Integration) {
    Write-Host "AIR log $log"
    $lines -match '^(CHAIN|ERROR|DEBUG)' | Write-Host
    if (@($lines -match '^CHAIN ').Count -ne 20) {throw "Expected 20 integration snapshots. See $log"}
    if ($lines -match '^(ERROR|\w*Error:)' -or $lines -notcontains 'DONE') {throw "Incomplete capture. See $log"}
    Get-FileHash $swf,"$Game/Rooms/rooms_begin.xml","$PSScriptRoot/integration.as.in",$log | ConvertTo-Json | Set-Content "$work/hashes.json"
    $oldGame = $env:REMAINS_GAME
    $oldLog = $env:REMAINS_CHAIN_LOG
    try {
        $env:REMAINS_GAME = $Game
        $env:REMAINS_CHAIN_LOG = $log
        & cargo test --locked -p remains-client session::air::air_inventory_chain -- --ignored --exact
        if ($LASTEXITCODE) {throw "Client integration failed. See $log"}
    } finally {
        $env:REMAINS_GAME = $oldGame
        $env:REMAINS_CHAIN_LOG = $oldLog
    }
    return
}
if ($Level0 -or $Level1) {
    Write-Host "AIR log $log"
    if ($lines -match '^(ERROR|\w*Error:)' -or $lines -notcontains 'DONE') {throw "Incomplete capture. See $log"}
    $example = if ($Level1) {"level1"} else {"level0"}
    $fixture = if ($Level1) {"$PSScriptRoot/level1.as.in"} else {"$PSScriptRoot/level0.xml"}
    Get-FileHash $swf,$fixture,$log | ConvertTo-Json | Set-Content "$work/hashes.json"
    & cargo run --release --locked -p remains-import --example $example -- $Game $log
    if ($LASTEXITCODE) {throw "$example failed. See $log"}
    return
}
if ($lines -match '^ERROR' -or $lines -notcontains 'DONE' -or ($lines -match '^T ').Count -ne 2900 -or ($lines -match '^B ').Count -ne 640 -or ($lines -match '^R ').Count -ne 120) {
    throw "Incomplete capture. See $log"
}
Get-FileHash $swf,"$Game/Rooms/rooms_begin.xml",$log | ConvertTo-Json | Set-Content "$work/hashes.json"
Write-Host "AIR log $log"
& cargo run --release --locked -p remains-replay -- $Game $log
if ($LASTEXITCODE) {throw "Replay failed. See $log"}
