#!/usr/bin/env python3
"""
Executa os testes de test_app.py (suíte original do backend Python) via HTTP real
contra o servidor Rust, usando um banco SQLite isolado (study_hub_test.db).

Uso:  python3 rust_backend/tests/run_parity.py
Os testes de migração de banco legado (19 e 22) dependem de init_db() em Python e são
cobertos por rust_backend/tests/run_migration.py.
"""
import os
import subprocess
import sys
import time
import types

import requests

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
BIN = os.path.join(ROOT, "rust_backend", "target", "release", "study-hub-server")
PORT = 18080
BASE = f"http://127.0.0.1:{PORT}"
TEST_DB = os.path.join(ROOT, "study_hub_test.db")
SKIP = {"test_migracao_banco_legado", "test_migracao_completa_banco_legado_para_owner"}


class Resp:
    def __init__(self, r):
        self._r = r
        self.status_code = r.status_code
        self.text = r.text

    def json(self):
        return self._r.json()


class TestClient:
    def __init__(self, _app=None):
        self.s = requests.Session()

    def get(self, path, **kw):
        return Resp(self.s.get(BASE + path, **kw))

    def post(self, path, **kw):
        return Resp(self.s.post(BASE + path, **kw))


def main():
    if not os.path.exists(BIN):
        print("Binário Rust não encontrado. Rode: cd rust_backend && cargo build --release")
        return 2
    for p in (TEST_DB, TEST_DB + ".pre_multiuser.bak"):
        if os.path.exists(p):
            os.remove(p)

    env = dict(os.environ)
    env.update({
        "STUDY_HUB_BASE_DIR": ROOT,
        "STUDY_HUB_DB_PATH": TEST_DB,
        "PORT": str(PORT),
        "STUDY_HUB_NO_SYNC": "1",
        "STUDY_HUB_NO_BROWSER": "1",
        "GOOGLE_CREDENTIALS_FILE": "/nonexistent/credentials.json",
        "GOOGLE_TOKEN_FILE": "/nonexistent/token.json",
    })
    proc = subprocess.Popen([BIN], cwd=ROOT, env=env, stdout=subprocess.DEVNULL)
    try:
        for _ in range(50):
            try:
                requests.get(BASE + "/", timeout=1)
                break
            except Exception:
                time.sleep(0.2)
        else:
            print("Servidor Rust não subiu.")
            return 2

        # Substitui o app FastAPI e o TestClient pelo cliente HTTP real
        fake_app = types.ModuleType("app")
        fake_app.app = None
        sys.modules["app"] = fake_app
        fake_tc = types.ModuleType("fastapi.testclient")
        fake_tc.TestClient = TestClient
        fake_fastapi = types.ModuleType("fastapi")
        sys.modules["fastapi"] = fake_fastapi
        sys.modules["fastapi.testclient"] = fake_tc

        sys.path.insert(0, ROOT)
        os.chdir(ROOT)
        import test_app  # noqa: E402  (login inicial roda no import)

        falhas = 0
        total = 0
        for nome in dir(test_app):
            if not nome.startswith("test_") or nome in SKIP:
                continue
            total += 1
            try:
                getattr(test_app, nome)()
            except Exception as e:  # noqa: BLE001
                falhas += 1
                import traceback
                print(f"❌ {nome}: {e!r}")
                traceback.print_exc()
        print(f"\nResultado: {total - falhas}/{total} testes passaram contra o servidor Rust.")
        return 1 if falhas else 0
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except Exception:
            proc.kill()
        for p in (TEST_DB, TEST_DB + ".pre_multiuser.bak"):
            if os.path.exists(p):
                os.remove(p)


if __name__ == "__main__":
    sys.exit(main())
