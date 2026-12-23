@echo off
title Build + Deploy Study Hub - Termux armv7/armv8l
setlocal enabledelayedexpansion

set "TERMUX_USER=u0_a158"
set "TERMUX_PORT=8022"
set "TERMUX_APP_DIR=/data/data/com.termux/files/home/server-manager/apps/estudos-sheets"
set "IMAGE_NAME=study-hub-termux-builder"
set "BIN_LOCAL=%~dp0rust_backend\target\armv7-linux-androideabi\release\study-hub-server"

echo ================================================================
echo  Study Hub - Build no PC (Docker) + Deploy para Termux (armv8l)
echo ================================================================
echo.

REM 1. Verifica Docker Desktop
where docker >nul 2>&1
if errorlevel 1 (
    echo [ERRO] Docker nao encontrado no PATH.
    echo Abra o Docker Desktop ou instale-o antes de continuar.
    pause
    exit /b 1
)

docker info >nul 2>&1
if errorlevel 1 (
    echo [ERRO] Docker Desktop parece estar fechado.
    echo Abra o Docker Desktop, aguarde iniciar e rode este script novamente.
    pause
    exit /b 1
)

REM 2. Garante a imagem do builder atualizada (usa cache do Docker em segundos quando nada mudou)
echo [1/4] Verificando imagem Docker '%IMAGE_NAME%' com Android NDK...
docker build -f "%~dp0Dockerfile.termux" -t %IMAGE_NAME% "%~dp0."
if errorlevel 1 (
    echo [ERRO] Falha ao criar imagem Docker do builder.
    pause
    exit /b 1
)

REM 3. Compila o backend Rust para armeabi-v7a (armv8l 32-bit no Termux)
echo.
    echo [2/4] Compilando rust_backend para Android/Termux...
docker run --rm ^
    -v "%~dp0rust_backend:/app" ^
    -v study-hub-cargo-registry:/usr/local/cargo/registry ^
    -v study-hub-cargo-git:/usr/local/cargo/git ^
    -w /app ^
    %IMAGE_NAME%
if errorlevel 1 (
    echo [ERRO] Falha na compilacao do backend Rust.
    pause
    exit /b 1
)

if not exist "%BIN_LOCAL%" (
    echo [ERRO] Binario nao encontrado em: %BIN_LOCAL%
    pause
    exit /b 1
)

REM 4. Procura Termux na rede (IPs .5 a .8 na porta 8022)
echo.
echo [3/4] Procurando Termux na porta %TERMUX_PORT% - IPs 192.168.15.5 a .8...
set "ip_encontrado="
for /L %%i in (5,1,8) do (
    set "ip=192.168.15.%%i"
    echo Testando !ip!...
    powershell -NoProfile -Command "$c = New-Object Net.Sockets.TcpClient; try { $a = $c.BeginConnect('!ip!', %TERMUX_PORT%, $null, $null); if ($a.AsyncWaitHandle.WaitOne(500, $false) -and $c.Connected) { exit 0 } else { exit 1 } } finally { $c.Close() }" >nul 2>&1
    if !errorlevel! equ 0 (
        set "ip_encontrado=!ip!"
        goto enviar
    )
)

echo.
echo [AVISO] Binario compilado com sucesso em:
echo   %BIN_LOCAL%
echo Mas nenhum Termux respondeu na porta %TERMUX_PORT% entre .5 e .8.
echo Verifique se "sshd" esta rodando no celular e tente novamente.
pause
exit /b 1

:enviar
echo.
echo [4/4] Termux encontrado em %ip_encontrado%! Enviando binario...
ssh -p %TERMUX_PORT% %TERMUX_USER%@%ip_encontrado% "mkdir -p %TERMUX_APP_DIR%/rust_backend/target/release"
if errorlevel 1 (
    echo [ERRO] Falha ao conectar via SSH no Termux.
    pause
    exit /b 1
)

scp -P %TERMUX_PORT% "%BIN_LOCAL%" %TERMUX_USER%@%ip_encontrado%:%TERMUX_APP_DIR%/rust_backend/target/release/study-hub-server.new
if errorlevel 1 (
    echo [ERRO] Falha ao enviar binario via SCP.
    pause
    exit /b 1
)

ssh -p %TERMUX_PORT% %TERMUX_USER%@%ip_encontrado% "mv -f %TERMUX_APP_DIR%/rust_backend/target/release/study-hub-server.new %TERMUX_APP_DIR%/rust_backend/target/release/study-hub-server && chmod +x %TERMUX_APP_DIR%/rust_backend/target/release/study-hub-server && touch %TERMUX_APP_DIR%/rust_backend/target/release/study-hub-server"
if errorlevel 1 (
    echo [ERRO] Falha ao ajustar permissao/timestamp no Termux.
    pause
    exit /b 1
)

echo.
echo ================================================================
echo  CONCLUIDO! Binario pronto no Termux em %ip_encontrado%.
echo  No celular, basta rodar: python3 start.py
echo  Nao vai recompilar no celular.
echo ================================================================
pause
