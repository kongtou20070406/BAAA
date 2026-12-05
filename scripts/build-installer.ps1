#Requires -Version 7.0
# 兼容旧入口，构建逻辑统一放在 build.ps1。
param(
    [switch]$SkipNpmInstall
)
& (Join-Path $PSScriptRoot 'build.ps1') -Mode Installer -SkipNpmInstall:$SkipNpmInstall
