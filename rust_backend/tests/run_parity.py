#!/usr/bin/env python3
"""
Suíte completa de paridade HTTP (29 testes) contra o servidor Rust compilado.
- Executa todos os 25 testes funcionais de test_app.py na ordem sequencial correta via HTTP real
  (incluindo importação JSON via POST /api/importarPlanilha no servidor Rust).
- Executa os 2 testes de migração de banco legado (Testes 19 e 22) inicializando o próprio binário Rust.
- Executa teste de interoperabilidade criptográfica e de sessões Python <-> Rust (Teste 28).
- Executa teste de upload base64 e segurança de /uploads/ no servidor Rust (Teste 29).

Uso: python3 rust_backend/tests/run_parity.py
"""
import base64
import os
import sqlite3
import subprocess
import sys
import time
import types

import requests

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
BIN = os.path.join(ROOT, "rust_backend", "target", "release", "study-hub-server")
PORT = 18080
BASE = f"http://127.0.0.1:{PORT}"
TEST_DB = os.path.join(ROOT, "study_hub_rust_parity.db")


class Resp:
    def __init__(self, r):
        self._r = r
        self.status_code = r.status_code
        self.text = r.text
        self.content = r.content
        self.cookies = r.cookies
        self.headers = r.headers

    def json(self):
        return self._r.json()


class HttpTestClient:
    def __init__(self, base_url=BASE):
        self.base_url = base_url
        self.s = requests.Session()

    def get(self, path, **kw):
        return Resp(self.s.get(self.base_url + path, **kw))

    def post(self, path, **kw):
        return Resp(self.s.post(self.base_url + path, **kw))


def start_rust_server(db_path, port):
    env = dict(os.environ)
    env.update({
        "STUDY_HUB_BASE_DIR": ROOT,
        "STUDY_HUB_DB_PATH": db_path,
        "PORT": str(port),
        "STUDY_HUB_NO_SYNC": "1",
        "STUDY_HUB_NO_BROWSER": "1",
        "GOOGLE_CREDENTIALS_FILE": "/nonexistent/credentials.json",
        "GOOGLE_TOKEN_FILE": "/nonexistent/token.json",
    })
    proc = subprocess.Popen(
        [BIN],
        cwd=ROOT,
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )
    base_url = f"http://127.0.0.1:{port}"
    for _ in range(60):
        if proc.poll() is not None:
            err = proc.stderr.read().decode("utf-8", errors="replace")
            raise RuntimeError(f"Servidor Rust encerrou prematuramente: {err}")
        try:
            requests.get(base_url + "/", timeout=1)
            return proc, base_url
        except Exception:
            time.sleep(0.15)
    proc.kill()
    raise RuntimeError(f"Servidor Rust não respondeu na porta {port}.")


def stop_rust_server(proc):
    proc.terminate()
    try:
        proc.wait(timeout=10)
    except Exception:
        proc.kill()


def test_rust_migracao_banco_legado():
    legacy_db = os.path.join(ROOT, "study_hub_rust_legacy19.db")
    legacy_bak = f"{legacy_db}.pre_multiuser.bak"
    for p in (legacy_db, legacy_bak):
        if os.path.exists(p):
            os.remove(p)

    conn = sqlite3.connect(legacy_db)
    cur = conn.cursor()
    cur.execute("""
    CREATE TABLE anotacoes (
        id TEXT PRIMARY KEY, data TEXT, materia TEXT, topico TEXT,
        conteudo TEXT, tags TEXT, link TEXT, anexo_nome TEXT, anexo_url TEXT
    )
    """)
    cur.execute("""
    CREATE TABLE tarefas (
        id TEXT PRIMARY KEY, data_criacao TEXT, titulo TEXT, categoria TEXT,
        status TEXT, prazo TEXT, prioridade TEXT, descricao TEXT, anexo_nome TEXT, anexo_url TEXT
    )
    """)
    cur.execute("INSERT INTO anotacoes VALUES ('NOTE-OLD', '01/01/2026', 'Outros', 'Nota Antiga', '<p>Ok</p>', '', '', '', '')")
    cur.execute("INSERT INTO tarefas VALUES ('TASK-OLD', '01/01/2026', 'Tarefa Antiga', 'Outros', 'Pendente', '', 'Média', '', '', '')")
    conn.commit()
    conn.close()

    proc = None
    try:
        proc, _ = start_rust_server(legacy_db, PORT + 1)
        conn2 = sqlite3.connect(legacy_db)
        cur2 = conn2.cursor()
        anot_cols = {r[1] for r in cur2.execute("PRAGMA table_info(anotacoes)").fetchall()}
        tar_cols = {r[1] for r in cur2.execute("PRAGMA table_info(tarefas)").fetchall()}
        tables = {r[0] for r in cur2.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()}
        assert "subcategoria" in anot_cols
        assert "user_id" in anot_cols
        assert "eisenhower" in tar_cols
        assert "user_id" in tar_cols
        assert "subcategorias" in tables
        assert "usuarios" in tables

        owner_row = cur2.execute(
            "SELECT id, is_admin, precisa_definir_senha FROM usuarios WHERE email='eu.elliasaugusto@gmail.com'"
        ).fetchone()
        assert owner_row is not None and owner_row[1] == 1 and owner_row[2] == 1
        anot_row = cur2.execute("SELECT topico, subcategoria, user_id FROM anotacoes WHERE id='NOTE-OLD'").fetchone()
        tar_row = cur2.execute("SELECT titulo, eisenhower, user_id FROM tarefas WHERE id='TASK-OLD'").fetchone()
        assert anot_row[0] == "Nota Antiga" and (anot_row[1] or "") == "" and anot_row[2] == owner_row[0]
        assert tar_row[0] == "Tarefa Antiga" and (tar_row[1] or "") == "" and tar_row[2] == owner_row[0]
        conn2.close()
    finally:
        if proc:
            stop_rust_server(proc)
        for p in (legacy_db, legacy_bak):
            if os.path.exists(p):
                os.remove(p)
    print("✅ Teste 19 (Rust): Migração segura de banco legado validada!")


def test_rust_migracao_completa_11_tabelas():
    legacy_full = os.path.join(ROOT, "study_hub_rust_legacy22.db")
    legacy_bak = f"{legacy_full}.pre_multiuser.bak"
    for p in (legacy_full, legacy_bak):
        if os.path.exists(p):
            os.remove(p)

    conn = sqlite3.connect(legacy_full)
    cur = conn.cursor()
    cur.execute("CREATE TABLE config (chave TEXT PRIMARY KEY, valor TEXT)")
    cur.execute("CREATE TABLE categorias (id INTEGER PRIMARY KEY AUTOINCREMENT, nome TEXT UNIQUE NOT NULL)")
    cur.execute("CREATE TABLE subcategorias (id INTEGER PRIMARY KEY AUTOINCREMENT, categoria TEXT NOT NULL, nome TEXT NOT NULL, UNIQUE(categoria, nome))")
    cur.execute("CREATE TABLE anotacoes (id TEXT PRIMARY KEY, data TEXT, materia TEXT, subcategoria TEXT DEFAULT '', topico TEXT, conteudo TEXT, tags TEXT, link TEXT, anexo_nome TEXT, anexo_url TEXT)")
    cur.execute("CREATE TABLE tarefas (id TEXT PRIMARY KEY, data_criacao TEXT, titulo TEXT, categoria TEXT, status TEXT, prazo TEXT, prioridade TEXT, descricao TEXT, anexo_nome TEXT, anexo_url TEXT, eisenhower TEXT DEFAULT '')")
    cur.execute("CREATE TABLE cursos (id TEXT PRIMARY KEY, nome TEXT, instituicao TEXT, categoria TEXT, carga_horaria TEXT, status TEXT, link TEXT)")
    cur.execute("CREATE TABLE flashcards (id TEXT PRIMARY KEY, categoria TEXT, frente TEXT, verso TEXT, nivel TEXT DEFAULT 'Novo', ultima_revisao TEXT DEFAULT 'Nunca')")
    cur.execute("CREATE TABLE pomodoro (id TEXT PRIMARY KEY, data TEXT, categoria TEXT, minutos INTEGER DEFAULT 25)")
    cur.execute("CREATE TABLE midias (id TEXT PRIMARY KEY, tipo TEXT, titulo TEXT, autor_diretor TEXT, ano TEXT, categoria TEXT, status TEXT, nota INTEGER, capa_url TEXT, link TEXT, resenha TEXT, citacoes TEXT, data_criacao TEXT, data_conclusao TEXT)")
    cur.execute("CREATE TABLE habitos (id TEXT PRIMARY KEY, nome TEXT NOT NULL, icone TEXT, cor TEXT, meta_semanal INTEGER)")
    cur.execute("CREATE TABLE habitos_registros (habito_id TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY (habito_id, data))")

    cur.execute("INSERT INTO config VALUES ('META_LIVROS_ANO', '24')")
    cur.execute("INSERT INTO categorias (nome) VALUES ('Categoria Real')")
    cur.execute("INSERT INTO subcategorias (categoria, nome) VALUES ('Categoria Real', 'Sub Real')")
    cur.execute("INSERT INTO anotacoes VALUES ('NOTE-R1', '01/11/2026', 'Categoria Real', 'Sub Real', 'Nota Real', '<p>Texto</p>', 'real', '', '', '')")
    cur.execute("INSERT INTO tarefas VALUES ('TASK-R1', '01/11/2026', 'Tarefa Real', 'Categoria Real', 'Pendente', '2026-12-01', 'Alta', '', '', '', 'fazer')")
    cur.execute("INSERT INTO cursos VALUES ('CRS-R1', 'Curso Real', 'USP', 'Categoria Real', '60', 'Em Andamento', '')")
    cur.execute("INSERT INTO flashcards VALUES ('FC-R1', 'Categoria Real', 'P?', 'R!', 'Novo', 'Nunca')")
    cur.execute("INSERT INTO pomodoro VALUES ('POMO-R1', '01/11/2026', 'Categoria Real', 45)")
    cur.execute("INSERT INTO midias VALUES ('MID-R1', 'Livro', 'Sapiens', 'Harari', '2011', 'Categoria Real', 'Concluído', 5, '', '', '', '', '01/11/2026', '05/11/2026')")
    cur.execute("INSERT INTO habitos VALUES ('HAB-01', 'Leitura Real', 'fa-solid fa-book', '#10b981', 7)")
    cur.execute("INSERT INTO habitos_registros VALUES ('HAB-01', '2026-11-01')")
    conn.commit()
    conn.close()

    proc1 = None
    proc2 = None
    try:
        # 1ª inicialização (migração + backup)
        proc1, _ = start_rust_server(legacy_full, PORT + 2)
        stop_rust_server(proc1)
        proc1 = None

        # 2ª inicialização (idempotência)
        proc2, base_url = start_rust_server(legacy_full, PORT + 2)
        assert os.path.exists(legacy_bak)

        conn2 = sqlite3.connect(legacy_full)
        cur2 = conn2.cursor()
        owner_row = cur2.execute(
            "SELECT id, is_admin, precisa_definir_senha FROM usuarios WHERE email='eu.elliasaugusto@gmail.com'"
        ).fetchone()
        assert owner_row is not None and owner_row[1] == 1 and owner_row[2] == 1
        oid = owner_row[0]

        for tabela in [
            "config", "categorias", "subcategorias", "anotacoes", "tarefas",
            "cursos", "flashcards", "pomodoro", "midias", "habitos", "habitos_registros",
        ]:
            total = cur2.execute(f"SELECT COUNT(*) FROM {tabela}").fetchone()[0]
            do_dono = cur2.execute(f"SELECT COUNT(*) FROM {tabela} WHERE user_id = ?", (oid,)).fetchone()[0]
            assert total == do_dono and total >= 1, f"Falha na migração da tabela {tabela}"
        conn2.close()

        leg_client = HttpTestClient(base_url)
        assert leg_client.get("/api/auth/me").json()["hasPendingMigration"] is True
        res1 = leg_client.post(
            "/api/auth/definirSenhaInicial",
            json={"email": "eu.elliasaugusto@gmail.com", "senha": "NovaSenhaMigrada123"},
        )
        assert res1.status_code == 200 and res1.json()["success"] is True

        res2 = leg_client.post(
            "/api/auth/definirSenhaInicial",
            json={"email": "eu.elliasaugusto@gmail.com", "senha": "TentativaInvalida123"},
        )
        assert res2.status_code == 400
    finally:
        if proc1:
            stop_rust_server(proc1)
        if proc2:
            stop_rust_server(proc2)
        for p in (legacy_full, legacy_bak):
            if os.path.exists(p):
                os.remove(p)
    print("✅ Teste 22 (Rust): Migração completa de 11 tabelas legadas + idempotência + 1º acesso validada!")


def test_interop_python_rust_auth(base_url, db_path):
    """Valida que hashes scrypt/pbkdf2 e sessões são 100% intercambiáveis entre Python e Rust."""
    import auth as py_auth
    import db as py_db

    old_db_path = py_db.DB_PATH
    py_db.DB_PATH = db_path
    try:
        # 1. Senha criada pelo Rust (/api/auth/registrar) deve verificar no Python
        c = HttpTestClient(base_url)
        res = c.post(
            "/api/auth/registrar",
            json={"nome": "Interop Rust", "email": "interop@rust.dev", "senha": "SenhaInterop#2026"},
        )
        assert res.status_code == 200 and res.json()["success"] is True
        rust_cookie = c.s.cookies.get("study_hub_session")
        assert rust_cookie

        conn = sqlite3.connect(db_path)
        row = conn.execute("SELECT id, senha_hash FROM usuarios WHERE email = 'interop@rust.dev'").fetchone()
        conn.close()
        assert row is not None
        assert py_auth.verificar_senha("SenhaInterop#2026", row[1]) is True
        assert py_auth.verificar_senha("SenhaErrada", row[1]) is False

        # Sessão criada pelo Rust deve ser reconhecida pelo Python
        py_user = py_auth.obter_usuario_por_token(rust_cookie)
        assert py_user is not None and py_user["email"] == "interop@rust.dev"

        # 2. Senha gerada pelo Python (scrypt) e sessão gerada pelo Python devem funcionar no Rust
        py_hash = py_auth.hash_senha("SenhaDoPython#2026")
        conn = sqlite3.connect(db_path)
        conn.execute("UPDATE usuarios SET senha_hash = ? WHERE id = ?", (py_hash, row[0]))
        conn.commit()
        conn.close()

        c2 = HttpTestClient(base_url)
        res_login = c2.post(
            "/api/auth/login",
            json={"email": "interop@rust.dev", "senha": "SenhaDoPython#2026"},
        )
        assert res_login.status_code == 200 and res_login.json()["success"] is True

        py_token = py_auth.criar_sessao(row[0], "PythonInteropAgent")
        r_me = requests.get(base_url + "/api/auth/me", headers={"Authorization": f"Bearer {py_token}"})
        assert r_me.status_code == 200 and r_me.json()["authenticated"] is True
        assert r_me.json()["user"]["email"] == "interop@rust.dev"
    finally:
        py_db.DB_PATH = old_db_path
    print("✅ Teste 28 (Interop): Hashes scrypt/pbkdf2 e sessões 100% compatíveis Python <-> Rust!")


def test_uploads_base64_e_seguranca(client, anon_client):
    payload = base64.b64encode(b"conteudo-rust-upload-ok").decode("ascii")
    res = client.post(
        "/api/uploadArquivoDrive",
        json=[{"fileName": "teste_rust.txt", "data": f"data:text/plain;base64,{payload}"}],
    )
    assert res.status_code == 200
    url = res.json()["url"]
    assert url.startswith("/uploads/")

    # Autenticado lê o arquivo com sucesso
    r_ok = client.get(url)
    assert r_ok.status_code == 200 and r_ok.content == b"conteudo-rust-upload-ok"

    # Não autenticado recebe 401
    assert anon_client.get(url).status_code == 401

    # Tentativa de path traversal bloqueada (403 ou 404)
    r_trav = client.get("/uploads/..%2Fapp.py")
    assert r_trav.status_code in (403, 404)

    # Limpa arquivo temporário criado no uploads/
    fpath = os.path.join(ROOT, url.lstrip("/"))
    if os.path.exists(fpath):
        os.remove(fpath)
    print("✅ Teste 29 (Uploads): Upload base64, download autenticado, proteção 401 e anti-traversal validados!")


def main():
    if not os.path.exists(BIN):
        print("❌ Binário Rust não encontrado. Rode: cd rust_backend && cargo build --release")
        return 2

    for p in (TEST_DB, TEST_DB + ".pre_multiuser.bak"):
        if os.path.exists(p):
            os.remove(p)

    proc = None
    try:
        proc, base_url = start_rust_server(TEST_DB, PORT)

        sys.path.insert(0, ROOT)
        os.chdir(ROOT)

        # Prepara stubs para que test_app.py use 100% o servidor Rust sem tocar no TEST_DB do Rust
        import db as py_db
        import importer as py_importer

        orig_init_db = py_db.init_db
        py_db.init_db = lambda: None  # O banco já foi inicializado pelo servidor Rust!

        fake_app = types.ModuleType("app")
        fake_app.app = None
        sys.modules["app"] = fake_app

        fake_tc = types.ModuleType("fastapi.testclient")
        fake_tc.TestClient = lambda _app=None: HttpTestClient(base_url)
        fake_fastapi = types.ModuleType("fastapi")
        sys.modules["fastapi"] = fake_fastapi
        sys.modules["fastapi.testclient"] = fake_tc

        import test_app  # noqa: E402

        py_db.init_db = orig_init_db

        # Redireciona importar_arquivo_json para POST /api/importarPlanilha no servidor Rust
        def rust_import_json(caminho_arquivo, user_id):
            alvo_client = test_app.client if user_id == test_app.OWNER_ID else test_app.client2
            with open(caminho_arquivo, "rb") as f:
                r = alvo_client.post(
                    "/api/importarPlanilha",
                    files={"arquivo": (os.path.basename(caminho_arquivo), f, "application/json")},
                )
            assert r.status_code == 200 and r.json()["success"] is True, f"Falha import JSON Rust: {r.text}"
            return r.json()["resumo"]

        py_importer.importar_arquivo_json = rust_import_json

        # Executa na EXATA ordem sequencial de test_app.py
        sequencia = [
            ("test_home", test_app.test_home),
            ("test_categorias", test_app.test_categorias),
            ("test_anotacoes", test_app.test_anotacoes),
            ("test_tarefas", test_app.test_tarefas),
            ("test_pomodoro", test_app.test_pomodoro),
            ("test_dashboard", test_app.test_dashboard),
            ("test_exportar_backup", test_app.test_exportar_backup),
            ("test_importar_xlsx", test_app.test_importar_xlsx),
            ("test_midias", test_app.test_midias),
            ("test_google_calendar", test_app.test_google_calendar),
            ("test_habitos_e_gamificacao", test_app.test_habitos_e_gamificacao),
            ("test_grafo_e_backlinks", test_app.test_grafo_e_backlinks),
            ("test_info_rede_mobile", test_app.test_info_rede_mobile),
            ("test_subcategorias_e_anotacoes_subcategoria", test_app.test_subcategorias_e_anotacoes_subcategoria),
            ("test_eisenhower_tarefas", test_app.test_eisenhower_tarefas),
            ("test_backup_json_novos_campos", test_app.test_backup_json_novos_campos),
            ("test_rust_migracao_banco_legado", test_rust_migracao_banco_legado),
            ("test_frontend_elementos_novos", test_app.test_frontend_elementos_novos),
            ("test_protecao_nao_autenticado", test_app.test_protecao_nao_autenticado),
            ("test_rust_migracao_completa_11_tabelas", test_rust_migracao_completa_11_tabelas),
            ("test_isolamento_multi_usuario", test_app.test_isolamento_multi_usuario),
            ("test_compartilhamento_hibrido_e_permissoes", test_app.test_compartilhamento_hibrido_e_permissoes),
            ("test_frontend_auth_e_compartilhamentos", test_app.test_frontend_auth_e_compartilhamentos),
            ("test_frontend_atelier_editorial", test_app.test_frontend_atelier_editorial),
            ("test_editar_excluir_categorias_e_subcategorias", test_app.test_editar_excluir_categorias_e_subcategorias),
            ("test_interop_python_rust_auth", lambda: test_interop_python_rust_auth(base_url, TEST_DB)),
            ("test_uploads_base64_e_seguranca", lambda: test_uploads_base64_e_seguranca(test_app.client, test_app.anon_client)),
        ]

        falhas = 0
        for nome, fn in sequencia:
            try:
                fn()
            except Exception as e:  # noqa: BLE001
                falhas += 1
                import traceback
                print(f"❌ {nome}: {e!r}")
                traceback.print_exc()

        total = len(sequencia)
        print(f"\n🎉 Resultado Paridade Rust: {total - falhas}/{total} blocos de teste aprovados!")
        return 1 if falhas else 0
    finally:
        if proc:
            stop_rust_server(proc)
        for p in (
            TEST_DB,
            TEST_DB + ".pre_multiuser.bak",
            os.path.join(ROOT, "study_hub_test.db"),
            os.path.join(ROOT, "study_hub_test.db.pre_multiuser.bak"),
        ):
            if os.path.exists(p):
                os.remove(p)


if __name__ == "__main__":
    sys.exit(main())
