#Requires -Version 7.0
param(
    [ValidateSet('Dev', 'Portable', 'Installer')][string]$Mode = 'Dev',
    [switch]$SignUpdate,
    [switch]$SkipNpmInstall
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$previousTarget = $env:CARGO_TARGET_DIR
$stage = $null
$temporaryZip = $null
Push-Location $repo
try {
    if ($SignUpdate -and $Mode -ne 'Installer') { throw '-SignUpdate 只用于 Installer' }
    if ($SignUpdate -and -not $env:TAURI_SIGNING_PRIVATE_KEY) { throw '签名发布需要 TAURI_SIGNING_PRIVATE_KEY' }
    $Mode = @{'dev'='Dev'; 'portable'='Portable'; 'installer'='Installer'}[$Mode.ToLowerInvariant()]
    $targetRoot = if ($previousTarget) { [IO.Path]::GetFullPath($previousTarget, $repo) } else { Join-Path $repo 'target' }
    $env:CARGO_TARGET_DIR = $targetRoot
    if (-not $SkipNpmInstall) {
        npm ci --no-audit --no-fund
        if ($LASTEXITCODE -ne 0) { throw '前端依赖安装失败；已有依赖且开发服务器占用文件时，可使用 -SkipNpmInstall' }
    }
    if (-not (Test-Path -LiteralPath 'node_modules/@tauri-apps/cli/tauri.js')) { throw '缺少前端依赖，请先运行 npm ci' }
    # Dev 也必须走 tauri build：打包前端并启用 custom-protocol，不能改成 cargo build。
    $buildArgs = @('build')
    if ($Mode -eq 'Installer') { $buildArgs += @('--bundles', 'nsis') } else { $buildArgs += '--no-bundle' }
    if ($Mode -eq 'Dev') { $buildArgs += '--debug' }
    if ($Mode -eq 'Installer') { $buildArgs += @('--features', 'installed-updater') }
    if ($SignUpdate) { $buildArgs += @('--config', 'src-tauri/tauri.updater.conf.json') }
    $buildArgs += @('--', '--no-default-features')
    node node_modules/@tauri-apps/cli/tauri.js @buildArgs
    if ($LASTEXITCODE -ne 0) { throw "$Mode 构建失败" }
    $buildProfile = if ($Mode -eq 'Dev') { 'debug' } else { 'release' }
    $output = Join-Path $env:CARGO_TARGET_DIR $buildProfile
    $exe = Join-Path $output 'baaa-app.exe'
    $watcher = Join-Path $output 'baaa-game-watch.exe'
    if (-not (Test-Path -LiteralPath $watcher -PathType Leaf)) { throw "未找到游戏监听程序：$watcher" }
    if (-not (Test-Path -LiteralPath $exe)) { throw "未找到程序：$exe" }
    if ($Mode -eq 'Dev') {
        Write-Output "独立 Debug 程序（已内置前端，无需 localhost 开发服务器）：$exe"
    } else {
        $version = (Get-Content 'src-tauri/tauri.conf.json' -Raw | ConvertFrom-Json).version
        if ($Mode -eq 'Installer') {
            $bundle = Join-Path $output 'bundle/nsis'
            $installer = Join-Path $bundle "BAAA_$($version)_x64-setup.exe"
            if (-not (Test-Path -LiteralPath $installer)) { throw "未找到安装包：$installer" }
            if ($SignUpdate) {
                if (-not (Test-Path -LiteralPath "$installer.sig")) { throw '未生成安装包签名' }
            }
            Write-Output "安装包：$installer"
        } else {
            $bundle = Join-Path $output 'bundle/portable'
            New-Item -ItemType Directory -Force $bundle | Out-Null
            $stage = Join-Path $bundle ([guid]::NewGuid().ToString('N'))
            $name = "BAAA_$($version)_x64-portable"
            $package = Join-Path $stage $name
            New-Item -ItemType Directory -Force $package | Out-Null
            Copy-Item -LiteralPath $exe, $watcher -Destination $package
            Copy-Item -LiteralPath (Join-Path $repo 'LICENSE'), (Join-Path $repo 'NOTICE.md') -Destination $package
            [IO.File]::WriteAllText((Join-Path $package 'baaa.portable'), '')
            $launcher = @('@echo off', 'setlocal', 'start "" "%~dp0baaa-app.exe" %*')
            [IO.File]::WriteAllText((Join-Path $package 'start.cmd'), ($launcher -join "`r`n") + "`r`n", [Text.Encoding]::ASCII)
            @"
BAAA 便携版

解压到可写目录，双击 baaa-app.exe 或 start.cmd 均使用程序旁的 data。备注和设置保存在 data/bax.db（独立于原版 BAX 数据目录）。
将 data 单独放在其他位置时，请将 BAAA_DATA_DIR 设置为该目录的完整路径。
需要已安装 WebView2 Runtime；此 ZIP 不自动安装它，WebView2 自身缓存也不保证位于 data 内。
切换版本前退出已运行的 BAAA。更新时保留旧 data 文件夹，复制到新版本启动器旁边。
ZIP 不包含已有用户数据。
"@ | Set-Content -LiteralPath (Join-Path $package 'README.txt') -Encoding utf8
            $temporaryZip = Join-Path $bundle "$([guid]::NewGuid().ToString('N')).zip"
            [IO.Compression.ZipFile]::CreateFromDirectory($stage, $temporaryZip)
            $zip = Join-Path $bundle "$name.zip"
            Move-Item -LiteralPath $temporaryZip -Destination $zip -Force
            Write-Output "便携 ZIP：$zip"
        }
    }
} finally {
    try {
        # 只清理本次创建的暂存目录，不触碰用户解压后的 data。
        if ($stage -and (Test-Path -LiteralPath $stage)) {
            $resolvedStage = (Resolve-Path -LiteralPath $stage).Path
            $resolvedBundle = (Resolve-Path -LiteralPath $bundle).Path.TrimEnd('\') + '\'
            if (-not $resolvedStage.StartsWith($resolvedBundle, [StringComparison]::OrdinalIgnoreCase)) { throw '暂存目录越界' }
            Remove-Item -LiteralPath $resolvedStage -Recurse -Force
        }
        if ($temporaryZip -and (Test-Path -LiteralPath $temporaryZip)) { Remove-Item -LiteralPath $temporaryZip -Force }
    } finally {
        $env:CARGO_TARGET_DIR = $previousTarget
        Pop-Location
    }
}
