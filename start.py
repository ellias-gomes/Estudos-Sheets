#!/usr/bin/env python3
import os
import sys
import webbrowser
import threading
import time

BASE_DIR = os.path.dirname(os.path.abspath(__file__))

# ================= BACKEND RUST (preferencial) COM FALLBACK PARA PYTHON =================
RUST_DIR = os.path.join(BASE_DIR, "rust_backend")
RUST_BIN = os.path.join(RUST_DIR, "target", "release", "study-hub-server")


def _cargo_bin():
    import shutil
    achado = shutil.which("cargo")
    if achado:
        return achado
    candidato = os.path.join(os.path.expanduser("~"), ".cargo", "bin", "cargo")
    return candidato if os.path.exists(candidato) else None


def _ram_total_mb():
    """Lê a RAM total em MB no Linux/Termux (usado para evitar OOM no J5 Prime)."""
    try:
        with open("/proc/meminfo", "r", encoding="utf-8") as f:
            for linha in f:
                if linha.startswith("MemTotal:"):
                    kb = int(linha.split()[1])
                    return kb // 1024
    except Exception:
        pass
    return 4096


def _rust_desatualizado():
    """True se o binário não existe ou algum fonte Rust é mais novo que ele."""
    if not os.path.exists(RUST_BIN):
        return True
    bin_mtime = os.path.getmtime(RUST_BIN)
    for raiz, _, arquivos in os.walk(os.path.join(RUST_DIR, "src")):
        for nome in arquivos:
            if os.path.getmtime(os.path.join(raiz, nome)) > bin_mtime:
                return True
    for nome in ("Cargo.toml", "Cargo.lock"):
        caminho = os.path.join(RUST_DIR, nome)
        if os.path.exists(caminho) and os.path.getmtime(caminho) > bin_mtime:
            return True
    return False


def _compilar_rust():
    """Compila o backend Rust com número de jobs seguro para a RAM do dispositivo."""
    cargo = _cargo_bin()
    if not cargo:
        return False

    import subprocess
    env = dict(os.environ)
    cargo_dir = os.path.dirname(cargo)
    if cargo_dir and cargo_dir not in env.get("PATH", "").split(os.pathsep):
        env["PATH"] = f"{cargo_dir}{os.pathsep}{env.get('PATH', '')}"

    pouca_ram = bool(os.environ.get("TERMUX_VERSION")) or _ram_total_mb() <= 3072
    jobs = "1" if pouca_ram else "2"
    print(f"🦀 Compilando backend Rust (-j {jobs}; apenas na 1ª vez ou após atualizações)...")
    try:
        r = subprocess.run(
            [cargo, "build", "--release", "-j", jobs],
            cwd=RUST_DIR,
            env=env,
        )
        return r.returncode == 0 and os.path.exists(RUST_BIN)
    except Exception as e:
        print(f"⚠️ Erro ao compilar Rust: {e}")
        return False


def _preparar_rust():
    """Compila (se necessário) e retorna True quando há binário Rust utilizável."""
    if (
        os.environ.get("STUDY_HUB_BACKEND", "").strip().lower() == "python"
        or os.environ.get("USE_PYTHON_BACKEND", "").strip().lower() in ("1", "true", "yes", "sim")
    ):
        return False
    if not os.path.isdir(RUST_DIR):
        return False
    if _rust_desatualizado():
        if not _cargo_bin():
            print("ℹ️ Rust/cargo não encontrado. Usando backend Python como fallback.")
            return False
        if not _compilar_rust():
            print("⚠️ Falha ao compilar o backend Rust. Usando backend Python como fallback.")
            return False
    return os.path.exists(RUST_BIN)


def _executar_rust():
    """Executa o servidor Rust. Retorna código de saída, ou None se não pôde iniciar."""
    import signal
    import subprocess

    env = dict(os.environ)
    env["STUDY_HUB_BASE_DIR"] = BASE_DIR

    for tentativa in range(2):
        try:
            proc = subprocess.Popen([RUST_BIN], cwd=BASE_DIR, env=env)
            break
        except OSError as e:
            # Ex.: Exec format error caso um binário de outra arquitetura exista em target/
            if tentativa == 0 and _cargo_bin():
                print(f"⚠️ Binário Rust incompatível ({e}). Recompilando para esta arquitetura...")
                try:
                    os.remove(RUST_BIN)
                except OSError:
                    pass
                if _compilar_rust():
                    continue
            print(f"⚠️ Não foi possível iniciar o binário Rust: {e}")
            return None

    def _encaminhar_sigterm(_signum, _frame):
        try:
            proc.terminate()
        except Exception:
            pass

    try:
        signal.signal(signal.SIGTERM, _encaminhar_sigterm)
    except Exception:
        pass

    while True:
        try:
            return proc.wait()
        except KeyboardInterrupt:
            # O Ctrl+C também chega ao filho, que faz o backup e encerra sozinho
            continue


if __name__ == "__main__" and _preparar_rust():
    codigo = _executar_rust()
    if codigo is not None:
        sys.exit(codigo)
    print("↩️ Voltando para o backend Python...")

# Se houver um ambiente virtual .venv e não estiver ativado, reexecuta dentro dele
venv_python = os.path.join(BASE_DIR, ".venv", "bin", "python3")
if os.path.exists(venv_python) and sys.executable != venv_python:
    os.execv(venv_python, [venv_python] + sys.argv)

import uvicorn
import socket
from gdrive_sync import status_drive, restaurar_backup_do_drive, enviar_backup_para_drive

def obter_ip_local():
    try:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.settimeout(0.5)
        s.connect(("8.8.8.8", 80))
        ip = s.getsockname()[0]
        s.close()
        return ip
    except Exception:
        return "127.0.0.1"

def abrir_navegador():
    time.sleep(1.2)
    url = "http://127.0.0.1:8000"
    print(f"\n🚀 Abrindo {url} no seu navegador...")
    webbrowser.open(url)

if __name__ == "__main__":
    os.chdir(BASE_DIR)
    ip_rede = obter_ip_local()
    print("=" * 65)
    print("🌟 Study Hub & Life OS - Servidor Local Iniciado")
    print("🖥️  No Computador:       http://127.0.0.1:8000")
    print(f"📱 No Celular / Tablet: http://{ip_rede}:8000  (Mesma rede Wi-Fi)")
    print("⚡ Pressione Ctrl+C para encerrar com backup automático.")
    print("=" * 65)

    # 1. SINCRONIZAÇÃO AO INICIAR
    print("\n🔄 [Inicialização] Verificando conexão com o Google Drive e Google Calendar...")
    try:
        st = status_drive()
        if st["status"] == "conectado":
            print("☁️ Conta Google conectada. Verificando se há novos dados...")
            res = restaurar_backup_do_drive()
            print(f"📥 {res.get('message', 'Sincronizado.')}")
        elif st["status"] == "pendente_autorizacao":
            print("🔑 credentials.json detectado. Abrindo navegador para autorizar Google Drive e Google Calendar...")
            try:
                from google_auth import get_google_credentials
                creds, err = get_google_credentials(interactive=True)
                if creds:
                    print("✅ Autorizado com sucesso! Google Drive e Google Calendar conectados.")
                else:
                    print(f"⚠️ Não foi possível autorizar agora: {err}")
            except Exception as e:
                print(f"ℹ️ Autorização pendente: {e}")
        else:
            print(f"ℹ️ Google Drive / Agenda: {st['mensagem']}")
    except Exception as e:
        print(f"⚠️ Aviso na verificação do Google: {e}")

    # Inicia o navegador em background
    threading.Thread(target=abrir_navegador, daemon=True).start()

    # Roda o servidor FastAPI em 0.0.0.0 (acessível no PC e na rede Wi-Fi local)
    try:
        porta = int(os.environ.get("PORT", 8080))
        uvicorn.run("app:app", host="0.0.0.0", port=porta, reload=False, log_level="info")
    finally:
        print("\n" + "=" * 65)
        print("💾 [Encerramento] Gravando backup de segurança dos seus dados...")
        try:
            st = status_drive()
            if st["status"] == "conectado":
                print("☁️ Enviando banco de dados e imagens para o Google Drive...")
                res = enviar_backup_para_drive()
                if res.get("success"):
                    print(f"✅ {res.get('message')}")
                else:
                    print(f"⚠️ {res.get('message')}")
            else:
                from gdrive_sync import criar_pacote_backup_local
                zip_path = criar_pacote_backup_local()
                print(f"📁 Backup local salvo com segurança em: {os.path.basename(zip_path)}")
                print("ℹ️ Para ativar o envio automático ao Google Drive, configure o credentials.json.")
        except Exception as e:
            print(f"⚠️ Erro ao gerar backup no encerramento: {e}")

        print("👋 Servidor encerrado. Bons estudos!")
        print("=" * 65)
