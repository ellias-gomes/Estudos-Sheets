import os
import re
import json
import base64
import time
import socket
import secrets
import requests
from datetime import datetime, timezone, timedelta
from urllib.parse import urlencode, urlparse, parse_qs
from fastapi import FastAPI, Request, UploadFile, File
from fastapi.responses import HTMLResponse, JSONResponse, FileResponse
from fastapi.middleware.cors import CORSMiddleware

from db import (
    init_db, get_connection, get_config, set_config, gerar_id_unico, seed_usuario_padrao,
    get_todas_categorias, adicionar_categoria, editar_categoria, excluir_categoria,
    get_todas_subcategorias, adicionar_subcategoria, editar_subcategoria, excluir_subcategoria,
    get_dashboard,
    get_todas_midias, salvar_midia_db, excluir_midia_db,
    get_habitos_dados, salvar_habito_db, alternar_registro_habito_db,
    excluir_habito_db, salvar_meta_leitura_db, get_grafo_conhecimento,
    obter_permissoes_recurso, pode_criar_no_espaco, obter_itens_acessiveis,
    remover_compartilhamentos_do_item,
    buscar_usuarios_compartilhamento_db, salvar_compartilhamento_db,
    listar_compartilhamentos_db, atualizar_compartilhamento_db,
    revogar_compartilhamento_db, obter_categorias_dono_db,
)
from auth import (
    DEFAULT_OWNER_EMAIL,
    normalizar_email, validar_email, hash_senha, verificar_senha,
    usuario_publico, criar_sessao, revogar_sessao,
    extrair_token_request, obter_usuario_request,
    definir_cookie_sessao, limpar_cookie_sessao, tem_migracao_pendente,
)
from importer import importar_arquivo_xlsx, importar_arquivo_json, exportar_todos_dados
from gdrive_sync import (
    enviar_backup_para_drive,
    restaurar_backup_do_drive,
    status_drive,
    is_sync_enabled,
    get_folder_name,
)
from google_auth import get_google_credentials, get_credentials_path, get_token_path, SCOPES
from media_fetcher import buscar_metadados_midia
from gcalendar_sync import sincronizar_tarefas_google_calendar, obter_eventos_google_calendar

BASE_DIR = os.path.dirname(os.path.abspath(__file__))
UPLOADS_DIR = os.path.join(BASE_DIR, "uploads")
STATIC_DIR = os.path.join(BASE_DIR, "static")

os.makedirs(UPLOADS_DIR, exist_ok=True)
os.makedirs(STATIC_DIR, exist_ok=True)

# Inicializa banco de dados (com migração automática idempotente)
init_db()

app = FastAPI(title="Study Hub & Life OS Local")

app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_credentials=True,
    allow_methods=["*"],
    allow_headers=["*"],
)


def salvar_arquivo_base64(file_obj):
    if not file_obj or not file_obj.get("data"):
        return {"url": "", "name": "", "directUrl": ""}

    raw_data = file_obj["data"]
    if "," in raw_data:
        raw_data = raw_data.split(",", 1)[1]

    file_bytes = base64.b64decode(raw_data)
    original_name = file_obj.get("fileName") or f"FILE_{int(time.time() * 1000)}.dat"
    clean_name = re.sub(r"[^a-zA-Z0-9_.-]", "_", original_name)
    unique_name = f"{int(time.time() * 1000)}_{clean_name}"

    filepath = os.path.join(UPLOADS_DIR, unique_name)
    with open(filepath, "wb") as f:
        f.write(file_bytes)

    url = f"/uploads/{unique_name}"
    return {
        "url": url,
        "name": original_name,
        "directUrl": url,
    }


def _nao_autenticado_response():
    return JSONResponse(
        status_code=401,
        content={
            "error": "Não autenticado.",
            "message": "Faça login para continuar.",
            "requireAuth": True,
        },
    )


# ================= ROTAS DE AUTENTICAÇÃO E CONTA =================

@app.get("/api/auth/me")
async def auth_me(request: Request):
    user = obter_usuario_request(request)
    if user:
        return JSONResponse(content={"authenticated": True, "user": user})
    return JSONResponse(content={
        "authenticated": False,
        "hasPendingMigration": tem_migracao_pendente(),
    })


@app.post("/api/auth/registrar")
async def auth_registrar(request: Request):
    try:
        body = await request.json()
    except Exception:
        body = {}

    nome = (body.get("nome") or "").strip()
    email = normalizar_email(body.get("email") or "")
    senha = body.get("senha") or ""

    if not validar_email(email):
        return JSONResponse(status_code=400, content={"success": False, "message": "Informe um e-mail válido."})
    if len(senha) < 6:
        return JSONResponse(status_code=400, content={"success": False, "message": "A senha deve ter pelo menos 6 caracteres."})

    conn = get_connection()
    cursor = conn.cursor()
    cursor.execute("SELECT * FROM usuarios WHERE email = ?", (email,))
    existente = cursor.fetchone()

    if existente:
        if int(existente["precisa_definir_senha"] or 0) == 1:
            nome_final = nome or existente["nome"]
            cursor.execute(
                "UPDATE usuarios SET nome = ?, senha_hash = ?, precisa_definir_senha = 0 WHERE id = ?",
                (nome_final, hash_senha(senha), existente["id"]),
            )
            conn.commit()
            cursor.execute("SELECT * FROM usuarios WHERE id = ?", (existente["id"],))
            row_user = cursor.fetchone()
            conn.close()

            user = usuario_publico(row_user)
            token = criar_sessao(user["id"], request.headers.get("User-Agent", ""))
            resp = JSONResponse(content={
                "success": True,
                "migrated": True,
                "user": user,
                "message": "Conta ativada com sucesso! Todos os seus dados foram carregados.",
            })
            definir_cookie_sessao(resp, token)
            return resp

        conn.close()
        return JSONResponse(status_code=400, content={"success": False, "message": "Este e-mail já está cadastrado."})

    if not nome:
        conn.close()
        return JSONResponse(status_code=400, content={"success": False, "message": "Informe seu nome completo."})

    is_admin = 1 if email == DEFAULT_OWNER_EMAIL else 0
    agora_iso = datetime.now(timezone.utc).isoformat()
    cursor.execute(
        """
        INSERT INTO usuarios (email, nome, senha_hash, precisa_definir_senha, is_admin, criado_em)
        VALUES (?, ?, ?, 0, ?, ?)
        """,
        (email, nome, hash_senha(senha), is_admin, agora_iso),
    )
    new_user_id = int(cursor.lastrowid)
    seed_usuario_padrao(conn, new_user_id)
    conn.commit()

    cursor.execute("SELECT * FROM usuarios WHERE id = ?", (new_user_id,))
    row_user = cursor.fetchone()
    conn.close()

    user = usuario_publico(row_user)
    token = criar_sessao(user["id"], request.headers.get("User-Agent", ""))
    resp = JSONResponse(content={
        "success": True,
        "user": user,
        "message": "Conta criada com sucesso!",
    })
    definir_cookie_sessao(resp, token)
    return resp


@app.post("/api/auth/login")
async def auth_login(request: Request):
    try:
        body = await request.json()
    except Exception:
        body = {}

    email = normalizar_email(body.get("email") or "")
    senha = body.get("senha") or ""

    if not email:
        return JSONResponse(status_code=400, content={"success": False, "message": "Informe seu e-mail."})

    conn = get_connection()
    cursor = conn.cursor()
    cursor.execute("SELECT * FROM usuarios WHERE email = ?", (email,))
    row = cursor.fetchone()
    conn.close()

    if row and int(row["precisa_definir_senha"] or 0) == 1:
        return JSONResponse(content={
            "success": False,
            "requirePasswordSetup": True,
            "email": row["email"],
            "nome": row["nome"],
            "message": "Conta migrada encontrada! Defina sua senha de primeiro acesso para liberar seus dados.",
        })

    if not row or not verificar_senha(senha, row["senha_hash"]):
        return JSONResponse(status_code=401, content={"success": False, "message": "E-mail ou senha incorretos."})

    user = usuario_publico(row)
    token = criar_sessao(user["id"], request.headers.get("User-Agent", ""))
    resp = JSONResponse(content={"success": True, "user": user})
    definir_cookie_sessao(resp, token)
    return resp


@app.post("/api/auth/definirSenhaInicial")
async def auth_definir_senha_inicial(request: Request):
    try:
        body = await request.json()
    except Exception:
        body = {}

    email = normalizar_email(body.get("email") or "")
    senha = body.get("senha") or ""
    nome = (body.get("nome") or "").strip()

    if not validar_email(email):
        return JSONResponse(status_code=400, content={"success": False, "message": "Informe um e-mail válido."})
    if len(senha) < 6:
        return JSONResponse(status_code=400, content={"success": False, "message": "A senha deve ter pelo menos 6 caracteres."})

    conn = get_connection()
    cursor = conn.cursor()
    cursor.execute("SELECT * FROM usuarios WHERE email = ?", (email,))
    row = cursor.fetchone()
    if not row or int(row["precisa_definir_senha"] or 0) != 1:
        conn.close()
        return JSONResponse(
            status_code=400,
            content={"success": False, "message": "Esta conta não está pendente de definição inicial de senha."},
        )

    nome_final = nome or row["nome"]
    cursor.execute(
        "UPDATE usuarios SET nome = ?, senha_hash = ?, precisa_definir_senha = 0 WHERE id = ?",
        (nome_final, hash_senha(senha), row["id"]),
    )
    conn.commit()
    cursor.execute("SELECT * FROM usuarios WHERE id = ?", (row["id"],))
    atual = cursor.fetchone()
    conn.close()

    user = usuario_publico(atual)
    token = criar_sessao(user["id"], request.headers.get("User-Agent", ""))
    resp = JSONResponse(content={
        "success": True,
        "user": user,
        "message": "Senha definida com sucesso! Seus dados estão prontos.",
    })
    definir_cookie_sessao(resp, token)
    return resp


@app.post("/api/auth/logout")
async def auth_logout(request: Request):
    token = extrair_token_request(request)
    if token:
        revogar_sessao(token)
    resp = JSONResponse(content={"success": True})
    limpar_cookie_sessao(resp)
    return resp


@app.post("/api/auth/alterarSenha")
async def auth_alterar_senha(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()

    try:
        body = await request.json()
    except Exception:
        body = {}

    senha_atual = body.get("senhaAtual") or ""
    nova_senha = body.get("novaSenha") or ""

    if len(nova_senha) < 6:
        return JSONResponse(status_code=400, content={"success": False, "message": "A nova senha deve ter pelo menos 6 caracteres."})

    conn = get_connection()
    cursor = conn.cursor()
    cursor.execute("SELECT senha_hash FROM usuarios WHERE id = ?", (user["id"],))
    row = cursor.fetchone()
    if not row or not verificar_senha(senha_atual, row["senha_hash"]):
        conn.close()
        return JSONResponse(status_code=400, content={"success": False, "message": "Senha atual incorreta."})

    cursor.execute("UPDATE usuarios SET senha_hash = ? WHERE id = ?", (hash_senha(nova_senha), user["id"]))
    conn.commit()
    conn.close()
    return JSONResponse(content={"success": True, "message": "Senha alterada com sucesso!"})


@app.post("/api/auth/atualizarPerfil")
async def auth_atualizar_perfil(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()

    try:
        body = await request.json()
    except Exception:
        body = {}

    nome = (body.get("nome") or "").strip()
    if not nome:
        return JSONResponse(status_code=400, content={"success": False, "message": "Informe um nome válido."})

    conn = get_connection()
    cursor = conn.cursor()
    cursor.execute("UPDATE usuarios SET nome = ? WHERE id = ?", (nome, user["id"]))
    conn.commit()
    cursor.execute("SELECT * FROM usuarios WHERE id = ?", (user["id"],))
    atual = cursor.fetchone()
    conn.close()
    return JSONResponse(content={
        "success": True,
        "user": usuario_publico(atual),
        "message": "Perfil atualizado com sucesso!",
    })


# ================= HANDLERS DOS ENDPOINTS =================

QUADRANTES_EISENHOWER = {"", "fazer", "agendar", "delegar", "eliminar"}


def api_getDashboardData(user):
    return get_dashboard(user["id"])


def api_getCategorias(user):
    return get_todas_categorias(user["id"])


def api_salvarCategoria(user, nome):
    sucesso, msg = adicionar_categoria(user["id"], nome)
    return {"success": sucesso, "message": msg}


def api_editarCategoria(user, nome_antigo, nome_novo):
    sucesso, msg = editar_categoria(user["id"], nome_antigo, nome_novo)
    return {"success": sucesso, "message": msg}


def api_excluirCategoria(user, nome):
    sucesso, msg = excluir_categoria(user["id"], nome)
    return {"success": sucesso, "message": msg}


def api_getSubcategorias(user, categoria=None):
    return get_todas_subcategorias(user["id"], categoria)


def api_salvarSubcategoria(user, categoria, nome):
    sucesso, msg = adicionar_subcategoria(user["id"], categoria, nome)
    return {"success": sucesso, "message": msg}


def api_editarSubcategoria(user, sub_id, novo_nome):
    try:
        sucesso, msg = editar_subcategoria(user["id"], int(sub_id), novo_nome)
        return {"success": sucesso, "message": msg}
    except (ValueError, TypeError):
        return {"success": False, "message": "ID de subcategoria inválido."}


def api_excluirSubcategoria(user, sub_id):
    try:
        sucesso, msg = excluir_subcategoria(user["id"], int(sub_id))
        return {"success": sucesso, "message": msg}
    except (ValueError, TypeError):
        return {"success": False, "message": "ID de subcategoria inválido."}


def api_getAnotacoes(user):
    conn = get_connection()
    itens = obter_itens_acessiveis(conn, user["id"], "anotacao")
    conn.close()

    resultado = []
    for r, perms, owner_info, shared_count in itens:
        resultado.append({
            "id": r["id"],
            "data": r["data"],
            "materia": r["materia"],
            "subcategoria": r["subcategoria"] or "",
            "topico": r["topico"],
            "conteudo": r["conteudo"],
            "tags": r["tags"],
            "link": r["link"],
            "anexoNome": r["anexo_nome"] or "",
            "anexoUrl": r["anexo_url"] or "",
            "capaUrl": r["capa_url"] or "" if "capa_url" in r.keys() else "",
            "capaPosicao": int(r["capa_posicao"]) if ("capa_posicao" in r.keys() and r["capa_posicao"] is not None) else 50,
            "icone": r["icone"] or "" if "icone" in r.keys() else "",
            "blocosJson": r["blocos_json"] or "" if "blocos_json" in r.keys() else "",
            "desenhoOverlayJson": r["desenho_overlay_json"] or "" if "desenho_overlay_json" in r.keys() else "",
            "larguraPagina": r["largura_pagina"] or "normal" if "largura_pagina" in r.keys() else "normal",
            "ownerId": owner_info["id"],
            "ownerNome": owner_info["nome"],
            "ownerEmail": owner_info["email"],
            "compartilhado": not perms["isOwner"],
            "compartilhadoComCount": shared_count,
            "permissoes": perms,
        })
    return resultado


def api_salvarAnotacao(user, dados):
    try:
        uid = user["id"]
        conn = get_connection()
        cursor = conn.cursor()

        anexo_nome = dados.get("anexoNome", "")
        anexo_url = dados.get("anexoUrl", "")

        materia = (dados.get("materia") or "").strip()
        subcategoria = (dados.get("subcategoria") or "").strip()
        aid = dados.get("id")

        if aid:
            cursor.execute(
                "SELECT user_id, materia, capa_url, capa_posicao, icone, desenho_overlay_json, largura_pagina FROM anotacoes WHERE id = ?",
                (aid,),
            )
            atual = cursor.fetchone()
            if not atual:
                conn.close()
                return {"success": False, "message": "Anotação não encontrada."}

            owner_id = int(atual["user_id"])
            perms = obter_permissoes_recurso(conn, uid, owner_id, "anotacao", aid, atual["materia"] or "")
            if not perms or not perms["podeEditar"]:
                conn.close()
                return {
                    "success": False,
                    "forbidden": True,
                    "message": "Você não tem permissão para editar esta anotação.",
                }

            if not perms["isOwner"] and materia != (atual["materia"] or ""):
                perms_dest = obter_permissoes_recurso(conn, uid, owner_id, "anotacao", aid, materia)
                if not perms_dest or not perms_dest["podeEditar"]:
                    conn.close()
                    return {
                        "success": False,
                        "forbidden": True,
                        "message": "Você não tem permissão para mover esta anotação para esta categoria.",
                    }

            if dados.get("arquivoData"):
                anexo = salvar_arquivo_base64(dados["arquivoData"])
                anexo_nome = anexo["name"]
                anexo_url = anexo["url"]

            if materia and subcategoria:
                cursor.execute(
                    "INSERT OR IGNORE INTO subcategorias (user_id, categoria, nome) VALUES (?, ?, ?)",
                    (owner_id, materia, subcategoria),
                )

            capa_url = dados["capaUrl"] if "capaUrl" in dados else (atual["capa_url"] or "")
            try:
                capa_posicao = int(dados["capaPosicao"]) if "capaPosicao" in dados else int(atual["capa_posicao"] if atual["capa_posicao"] is not None else 50)
            except Exception:
                capa_posicao = 50
            capa_posicao = max(0, min(100, capa_posicao))
            icone = dados["icone"] if "icone" in dados else (atual["icone"] or "")
            blocos_json = dados["blocosJson"] if "blocosJson" in dados else ""
            desenho_overlay_json = dados["desenhoOverlayJson"] if "desenhoOverlayJson" in dados else (atual["desenho_overlay_json"] or "")
            largura_pagina = dados["larguraPagina"] if "larguraPagina" in dados else (atual["largura_pagina"] or "normal")
            if largura_pagina not in ("normal", "wide"):
                largura_pagina = "normal"

            cursor.execute(
                """
                UPDATE anotacoes
                SET materia = ?, subcategoria = ?, topico = ?, conteudo = ?, tags = ?, link = ?, anexo_nome = ?, anexo_url = ?,
                    capa_url = ?, capa_posicao = ?, icone = ?, blocos_json = ?, desenho_overlay_json = ?, largura_pagina = ?
                WHERE id = ?
                """,
                (
                    materia,
                    subcategoria,
                    dados.get("topico", ""),
                    dados.get("conteudo", ""),
                    dados.get("tags", ""),
                    dados.get("link", ""),
                    anexo_nome,
                    anexo_url,
                    capa_url,
                    capa_posicao,
                    icone,
                    blocos_json,
                    desenho_overlay_json,
                    largura_pagina,
                    aid,
                ),
            )
            conn.commit()
            conn.close()
            return {"success": True, "message": "Anotação atualizada!", "id": aid}

        target_owner_id = int(dados.get("ownerUserId") or uid)
        if not pode_criar_no_espaco(conn, uid, target_owner_id, "anotacao", materia):
            conn.close()
            return {
                "success": False,
                "forbidden": True,
                "message": "Sem permissão de escrita para criar anotação neste espaço.",
            }

        if dados.get("arquivoData"):
            anexo = salvar_arquivo_base64(dados["arquivoData"])
            anexo_nome = anexo["name"]
            anexo_url = anexo["url"]

        if materia and subcategoria:
            cursor.execute(
                "INSERT OR IGNORE INTO subcategorias (user_id, categoria, nome) VALUES (?, ?, ?)",
                (target_owner_id, materia, subcategoria),
            )

        novo_id = gerar_id_unico("NOTE")
        data_atual = datetime.now().strftime("%d/%m/%Y %H:%M")
        capa_url = dados.get("capaUrl", "") or ""
        try:
            capa_posicao = max(0, min(100, int(dados.get("capaPosicao", 50))))
        except Exception:
            capa_posicao = 50
        icone = dados.get("icone", "") or ""
        blocos_json = dados.get("blocosJson", "") or ""
        desenho_overlay_json = dados.get("desenhoOverlayJson", "") or ""
        largura_pagina = dados.get("larguraPagina", "normal") or "normal"
        if largura_pagina not in ("normal", "wide"):
            largura_pagina = "normal"

        cursor.execute(
            """
            INSERT INTO anotacoes (
                id, user_id, data, materia, subcategoria, topico, conteudo, tags, link, anexo_nome, anexo_url,
                capa_url, capa_posicao, icone, blocos_json, desenho_overlay_json, largura_pagina
            )
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
            (
                novo_id,
                target_owner_id,
                data_atual,
                materia,
                subcategoria,
                dados.get("topico", ""),
                dados.get("conteudo", ""),
                dados.get("tags", ""),
                dados.get("link", ""),
                anexo_nome,
                anexo_url,
                capa_url,
                capa_posicao,
                icone,
                blocos_json,
                desenho_overlay_json,
                largura_pagina,
            ),
        )
        conn.commit()
        conn.close()
        return {"success": True, "message": "Anotação salva com sucesso!", "id": novo_id}
    except Exception as e:
        return {"success": False, "message": str(e)}


def api_excluirAnotacao(user, aid):
    try:
        conn = get_connection()
        cursor = conn.cursor()
        cursor.execute("SELECT user_id, materia FROM anotacoes WHERE id = ?", (aid,))
        atual = cursor.fetchone()
        if not atual:
            conn.close()
            return {"success": False, "message": "Anotação não encontrada."}

        perms = obter_permissoes_recurso(conn, user["id"], atual["user_id"], "anotacao", aid, atual["materia"] or "")
        if not perms or not perms["podeExcluir"]:
            conn.close()
            return {"success": False, "forbidden": True, "message": "Sem permissão para excluir esta anotação."}

        cursor.execute("DELETE FROM anotacoes WHERE id = ?", (aid,))
        remover_compartilhamentos_do_item(conn, int(atual["user_id"]), "anotacao", aid)
        conn.commit()
        conn.close()
        return {"success": True, "message": "Anotação excluída!"}
    except Exception as e:
        return {"success": False, "message": str(e)}


def api_getTarefas(user):
    conn = get_connection()
    itens = obter_itens_acessiveis(conn, user["id"], "tarefa")
    conn.close()

    resultado = []
    for r, perms, owner_info, shared_count in itens:
        resultado.append({
            "id": r["id"],
            "dataCriacao": r["data_criacao"],
            "titulo": r["titulo"],
            "categoria": r["categoria"],
            "status": r["status"],
            "prazo": r["prazo"],
            "prioridade": r["prioridade"],
            "descricao": r["descricao"] or "",
            "anexoNome": r["anexo_nome"] or "",
            "anexoUrl": r["anexo_url"] or "",
            "eisenhower": r["eisenhower"] or "",
            "ownerId": owner_info["id"],
            "ownerNome": owner_info["nome"],
            "ownerEmail": owner_info["email"],
            "compartilhado": not perms["isOwner"],
            "compartilhadoComCount": shared_count,
            "permissoes": perms,
        })
    return resultado


def api_salvarTarefa(user, dados):
    try:
        uid = user["id"]
        conn = get_connection()
        cursor = conn.cursor()

        anexo_nome = dados.get("anexoNome", "")
        anexo_url = dados.get("anexoUrl", "")
        categoria = (dados.get("categoria") or "").strip()

        eisenhower = (dados.get("eisenhower") or "").strip().lower()
        if eisenhower not in QUADRANTES_EISENHOWER:
            eisenhower = ""

        tid = dados.get("id")
        if tid:
            cursor.execute("SELECT user_id, categoria FROM tarefas WHERE id = ?", (tid,))
            atual = cursor.fetchone()
            if not atual:
                conn.close()
                return {"success": False, "message": "Tarefa não encontrada."}

            owner_id = int(atual["user_id"])
            perms = obter_permissoes_recurso(conn, uid, owner_id, "tarefa", tid, atual["categoria"] or "")
            if not perms or not perms["podeEditar"]:
                conn.close()
                return {"success": False, "forbidden": True, "message": "Sem permissão para editar esta tarefa."}

            if not perms["isOwner"] and categoria != (atual["categoria"] or ""):
                perms_dest = obter_permissoes_recurso(conn, uid, owner_id, "tarefa", tid, categoria)
                if not perms_dest or not perms_dest["podeEditar"]:
                    conn.close()
                    return {
                        "success": False,
                        "forbidden": True,
                        "message": "Você não tem permissão para mover esta tarefa para esta categoria.",
                    }

            if dados.get("arquivoData"):
                anexo = salvar_arquivo_base64(dados["arquivoData"])
                anexo_nome = anexo["name"]
                anexo_url = anexo["url"]

            cursor.execute(
                """
                UPDATE tarefas
                SET titulo = ?, categoria = ?, status = ?, prazo = ?, prioridade = ?, descricao = ?, anexo_nome = ?, anexo_url = ?, eisenhower = ?
                WHERE id = ?
                """,
                (
                    dados.get("titulo", ""),
                    categoria,
                    dados.get("status", "Pendente"),
                    dados.get("prazo", ""),
                    dados.get("prioridade", "Média"),
                    dados.get("descricao", ""),
                    anexo_nome,
                    anexo_url,
                    eisenhower,
                    tid,
                ),
            )
            conn.commit()
            conn.close()
            return {"success": True, "message": "Tarefa atualizada!", "id": tid}

        target_owner_id = int(dados.get("ownerUserId") or uid)
        if not pode_criar_no_espaco(conn, uid, target_owner_id, "tarefa", categoria):
            conn.close()
            return {
                "success": False,
                "forbidden": True,
                "message": "Sem permissão de escrita para criar tarefa neste espaço.",
            }

        if dados.get("arquivoData"):
            anexo = salvar_arquivo_base64(dados["arquivoData"])
            anexo_nome = anexo["name"]
            anexo_url = anexo["url"]

        novo_id = gerar_id_unico("TASK")
        data_atual = datetime.now().strftime("%d/%m/%Y")
        cursor.execute(
            """
            INSERT INTO tarefas (id, user_id, data_criacao, titulo, categoria, status, prazo, prioridade, descricao, anexo_nome, anexo_url, eisenhower)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
            (
                novo_id,
                target_owner_id,
                data_atual,
                dados.get("titulo", ""),
                categoria,
                dados.get("status", "Pendente"),
                dados.get("prazo", ""),
                dados.get("prioridade", "Média"),
                dados.get("descricao", ""),
                anexo_nome,
                anexo_url,
                eisenhower,
            ),
        )
        conn.commit()
        conn.close()
        return {"success": True, "message": "Tarefa salva com sucesso!", "id": novo_id}
    except Exception as e:
        return {"success": False, "message": str(e)}


def api_atualizarStatusTarefa(user, tid, novo_status):
    try:
        conn = get_connection()
        cursor = conn.cursor()
        cursor.execute("SELECT user_id, categoria FROM tarefas WHERE id = ?", (tid,))
        atual = cursor.fetchone()
        if not atual:
            conn.close()
            return {"success": False, "message": "Tarefa não encontrada."}

        perms = obter_permissoes_recurso(conn, user["id"], atual["user_id"], "tarefa", tid, atual["categoria"] or "")
        if not perms or not perms["podeEditar"]:
            conn.close()
            return {"success": False, "forbidden": True, "message": "Sem permissão para atualizar esta tarefa."}

        cursor.execute("UPDATE tarefas SET status = ? WHERE id = ?", (novo_status, tid))
        conn.commit()
        conn.close()
        return {"success": True, "message": "Status atualizado!"}
    except Exception as e:
        return {"success": False, "message": str(e)}


def api_atualizarEisenhowerTarefa(user, tid, quadrante):
    try:
        q = (quadrante or "").strip().lower()
        if q not in QUADRANTES_EISENHOWER:
            return {"success": False, "message": "Quadrante inválido."}
        conn = get_connection()
        cursor = conn.cursor()
        cursor.execute("SELECT user_id, categoria FROM tarefas WHERE id = ?", (tid,))
        atual = cursor.fetchone()
        if not atual:
            conn.close()
            return {"success": False, "message": "Tarefa não encontrada."}

        perms = obter_permissoes_recurso(conn, user["id"], atual["user_id"], "tarefa", tid, atual["categoria"] or "")
        if not perms or not perms["podeEditar"]:
            conn.close()
            return {"success": False, "forbidden": True, "message": "Sem permissão para atualizar esta tarefa."}

        cursor.execute("UPDATE tarefas SET eisenhower = ? WHERE id = ?", (q, tid))
        conn.commit()
        conn.close()
        return {"success": True, "message": "Quadrante atualizado!"}
    except Exception as e:
        return {"success": False, "message": str(e)}


def api_excluirTarefa(user, tid):
    try:
        conn = get_connection()
        cursor = conn.cursor()
        cursor.execute("SELECT user_id, categoria FROM tarefas WHERE id = ?", (tid,))
        atual = cursor.fetchone()
        if not atual:
            conn.close()
            return {"success": False, "message": "Tarefa não encontrada."}

        perms = obter_permissoes_recurso(conn, user["id"], atual["user_id"], "tarefa", tid, atual["categoria"] or "")
        if not perms or not perms["podeExcluir"]:
            conn.close()
            return {"success": False, "forbidden": True, "message": "Sem permissão para excluir esta tarefa."}

        cursor.execute("DELETE FROM tarefas WHERE id = ?", (tid,))
        remover_compartilhamentos_do_item(conn, int(atual["user_id"]), "tarefa", tid)
        conn.commit()
        conn.close()
        return {"success": True, "message": "Tarefa excluída!"}
    except Exception as e:
        return {"success": False, "message": str(e)}


def api_getCursos(user):
    conn = get_connection()
    itens = obter_itens_acessiveis(conn, user["id"], "curso")
    conn.close()

    resultado = []
    for r, perms, owner_info, shared_count in itens:
        resultado.append({
            "id": r["id"],
            "nome": r["nome"],
            "instituicao": r["instituicao"],
            "categoria": r["categoria"],
            "cargaHoraria": r["carga_horaria"],
            "status": r["status"],
            "link": r["link"],
            "ownerId": owner_info["id"],
            "ownerNome": owner_info["nome"],
            "ownerEmail": owner_info["email"],
            "compartilhado": not perms["isOwner"],
            "compartilhadoComCount": shared_count,
            "permissoes": perms,
        })
    return resultado


def api_salvarCurso(user, dados):
    try:
        uid = user["id"]
        conn = get_connection()
        cursor = conn.cursor()
        categoria = (dados.get("categoria") or "").strip()
        cid = dados.get("id")

        if cid:
            cursor.execute("SELECT user_id, categoria FROM cursos WHERE id = ?", (cid,))
            atual = cursor.fetchone()
            if not atual:
                conn.close()
                return {"success": False, "message": "Curso não encontrado."}
            owner_id = int(atual["user_id"])
            perms = obter_permissoes_recurso(conn, uid, owner_id, "curso", cid, atual["categoria"] or "")
            if not perms or not perms["podeEditar"]:
                conn.close()
                return {"success": False, "forbidden": True, "message": "Sem permissão para editar este curso."}

            if not perms["isOwner"] and categoria != (atual["categoria"] or ""):
                perms_dest = obter_permissoes_recurso(conn, uid, owner_id, "curso", cid, categoria)
                if not perms_dest or not perms_dest["podeEditar"]:
                    conn.close()
                    return {
                        "success": False,
                        "forbidden": True,
                        "message": "Você não tem permissão para mover este curso para esta categoria.",
                    }

            cursor.execute(
                """
                UPDATE cursos
                SET nome = ?, instituicao = ?, categoria = ?, carga_horaria = ?, status = ?, link = ?
                WHERE id = ?
                """,
                (
                    dados.get("nome", ""),
                    dados.get("instituicao", ""),
                    categoria,
                    dados.get("cargaHoraria", ""),
                    dados.get("status", "Em Andamento"),
                    dados.get("link", ""),
                    cid,
                ),
            )
            conn.commit()
            conn.close()
            return {"success": True, "message": "Curso atualizado!", "id": cid}

        target_owner_id = int(dados.get("ownerUserId") or uid)
        if not pode_criar_no_espaco(conn, uid, target_owner_id, "curso", categoria):
            conn.close()
            return {"success": False, "forbidden": True, "message": "Sem permissão para criar curso neste espaço."}

        novo_cid = gerar_id_unico("CRS")
        cursor.execute(
            """
            INSERT INTO cursos (id, user_id, nome, instituicao, categoria, carga_horaria, status, link)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?)
            """,
            (
                novo_cid,
                target_owner_id,
                dados.get("nome", ""),
                dados.get("instituicao", ""),
                categoria,
                dados.get("cargaHoraria", ""),
                dados.get("status", "Em Andamento"),
                dados.get("link", ""),
            ),
        )
        conn.commit()
        conn.close()
        return {"success": True, "message": "Curso salvo!", "id": novo_cid}
    except Exception as e:
        return {"success": False, "message": str(e)}


def api_excluirCurso(user, cid):
    try:
        conn = get_connection()
        cursor = conn.cursor()
        cursor.execute("SELECT user_id, categoria FROM cursos WHERE id = ?", (cid,))
        atual = cursor.fetchone()
        if not atual:
            conn.close()
            return {"success": False, "message": "Curso não encontrado."}

        perms = obter_permissoes_recurso(conn, user["id"], atual["user_id"], "curso", cid, atual["categoria"] or "")
        if not perms or not perms["podeExcluir"]:
            conn.close()
            return {"success": False, "forbidden": True, "message": "Sem permissão para excluir este curso."}

        cursor.execute("DELETE FROM cursos WHERE id = ?", (cid,))
        remover_compartilhamentos_do_item(conn, int(atual["user_id"]), "curso", cid)
        conn.commit()
        conn.close()
        return {"success": True, "message": "Curso excluído!"}
    except Exception as e:
        return {"success": False, "message": str(e)}


def api_getFlashcards(user):
    conn = get_connection()
    itens = obter_itens_acessiveis(conn, user["id"], "flashcard")
    conn.close()

    resultado = []
    for r, perms, owner_info, shared_count in itens:
        resultado.append({
            "id": r["id"],
            "categoria": r["categoria"],
            "frente": r["frente"],
            "verso": r["verso"],
            "nivel": r["nivel"] or "Novo",
            "ultimaRevisao": r["ultima_revisao"] or "Nunca",
            "ownerId": owner_info["id"],
            "ownerNome": owner_info["nome"],
            "ownerEmail": owner_info["email"],
            "compartilhado": not perms["isOwner"],
            "compartilhadoComCount": shared_count,
            "permissoes": perms,
        })
    return resultado


def api_salvarFlashcard(user, dados):
    try:
        uid = user["id"]
        conn = get_connection()
        cursor = conn.cursor()
        categoria = (dados.get("categoria") or "").strip()
        fid = dados.get("id")

        if fid:
            cursor.execute("SELECT user_id, categoria FROM flashcards WHERE id = ?", (fid,))
            atual = cursor.fetchone()
            if not atual:
                conn.close()
                return {"success": False, "message": "Flashcard não encontrado."}
            owner_id = int(atual["user_id"])
            perms = obter_permissoes_recurso(conn, uid, owner_id, "flashcard", fid, atual["categoria"] or "")
            if not perms or not perms["podeEditar"]:
                conn.close()
                return {"success": False, "forbidden": True, "message": "Sem permissão para editar este flashcard."}

            if not perms["isOwner"] and categoria != (atual["categoria"] or ""):
                perms_dest = obter_permissoes_recurso(conn, uid, owner_id, "flashcard", fid, categoria)
                if not perms_dest or not perms_dest["podeEditar"]:
                    conn.close()
                    return {
                        "success": False,
                        "forbidden": True,
                        "message": "Você não tem permissão para mover este flashcard para esta categoria.",
                    }

            cursor.execute(
                """
                UPDATE flashcards SET categoria = ?, frente = ?, verso = ? WHERE id = ?
                """,
                (categoria, dados.get("frente", ""), dados.get("verso", ""), fid),
            )
            conn.commit()
            conn.close()
            return {"success": True, "message": "Flashcard atualizado!", "id": fid}

        target_owner_id = int(dados.get("ownerUserId") or uid)
        if not pode_criar_no_espaco(conn, uid, target_owner_id, "flashcard", categoria):
            conn.close()
            return {"success": False, "forbidden": True, "message": "Sem permissão para criar flashcard neste espaço."}

        novo_fid = gerar_id_unico("FC")
        cursor.execute(
            """
            INSERT INTO flashcards (id, user_id, categoria, frente, verso, nivel, ultima_revisao)
            VALUES (?, ?, ?, ?, ?, 'Novo', '')
            """,
            (
                novo_fid,
                target_owner_id,
                categoria,
                dados.get("frente", ""),
                dados.get("verso", ""),
            ),
        )
        conn.commit()
        conn.close()
        return {"success": True, "message": "Flashcard criado!", "id": novo_fid}
    except Exception as e:
        return {"success": False, "message": str(e)}


def api_atualizarNivelFlashcard(user, fid, nivel):
    try:
        conn = get_connection()
        cursor = conn.cursor()
        cursor.execute("SELECT user_id, categoria FROM flashcards WHERE id = ?", (fid,))
        atual = cursor.fetchone()
        if not atual:
            conn.close()
            return {"success": False, "message": "Flashcard não encontrado."}

        perms = obter_permissoes_recurso(conn, user["id"], atual["user_id"], "flashcard", fid, atual["categoria"] or "")
        if not perms or not perms["podeEditar"]:
            conn.close()
            return {"success": False, "forbidden": True, "message": "Sem permissão para alterar este flashcard."}

        hoje = datetime.now().strftime("%d/%m/%Y")
        cursor.execute("UPDATE flashcards SET nivel = ?, ultima_revisao = ? WHERE id = ?", (nivel, hoje, fid))
        conn.commit()
        conn.close()
        return {"success": True}
    except Exception as e:
        return {"success": False, "message": str(e)}


def api_excluirFlashcard(user, fid):
    try:
        conn = get_connection()
        cursor = conn.cursor()
        cursor.execute("SELECT user_id, categoria FROM flashcards WHERE id = ?", (fid,))
        atual = cursor.fetchone()
        if not atual:
            conn.close()
            return {"success": False, "message": "Flashcard não encontrado."}

        perms = obter_permissoes_recurso(conn, user["id"], atual["user_id"], "flashcard", fid, atual["categoria"] or "")
        if not perms or not perms["podeExcluir"]:
            conn.close()
            return {"success": False, "forbidden": True, "message": "Sem permissão para excluir este flashcard."}

        cursor.execute("DELETE FROM flashcards WHERE id = ?", (fid,))
        remover_compartilhamentos_do_item(conn, int(atual["user_id"]), "flashcard", fid)
        conn.commit()
        conn.close()
        return {"success": True, "message": "Flashcard excluído!"}
    except Exception as e:
        return {"success": False, "message": str(e)}


def api_registrarSessaoPomodoro(user, categoria, minutos):
    try:
        conn = get_connection()
        cursor = conn.cursor()
        pid = gerar_id_unico("POMO")
        data_atual = datetime.now().strftime("%d/%m/%Y %H:%M")
        cursor.execute(
            """
            INSERT INTO pomodoro (id, user_id, data, categoria, minutos)
            VALUES (?, ?, ?, ?, ?)
            """,
            (pid, user["id"], data_atual, categoria or "Geral", int(minutos) if minutos else 25),
        )
        conn.commit()
        conn.close()
        return {"success": True, "message": f"Sessão de {minutos} min registrada com sucesso!"}
    except Exception as e:
        return {"success": False, "message": str(e)}


def api_uploadImagemEditor(user, file_obj):
    res = salvar_arquivo_base64(file_obj)
    return {"directUrl": res["directUrl"]}


def api_uploadArquivoDrive(user, file_obj):
    return salvar_arquivo_base64(file_obj)


DEFAULT_GEMINI_MODEL = "gemini-2.5-flash"

GEMINI_MODELOS_PADRAO = [
    {"id": "gemini-2.5-flash", "name": "Gemini 2.5 Flash", "description": "Rápido e equilibrado (recomendado)"},
    {"id": "gemini-2.5-pro", "name": "Gemini 2.5 Pro", "description": "Raciocínio avançado e sínteses profundas"},
    {"id": "gemini-2.5-flash-lite", "name": "Gemini 2.5 Flash-Lite", "description": "Ultra leve e econômico"},
    {"id": "gemini-2.0-flash", "name": "Gemini 2.0 Flash", "description": "Geração anterior rápida e estável"},
    {"id": "gemini-1.5-pro", "name": "Gemini 1.5 Pro", "description": "Contexto longo clássico"},
    {"id": "gemini-1.5-flash", "name": "Gemini 1.5 Flash", "description": "Leve e econômico (legado)"},
]


def _sanitizar_modelo_gemini(modelo: str) -> str:
    m = (modelo or "").strip()
    if m.startswith("models/"):
        m = m[len("models/"):]
    if not m or not re.fullmatch(r"[A-Za-z0-9._-]{2,100}", m):
        return DEFAULT_GEMINI_MODEL
    return m


def _mascarar_segredo(valor: str) -> str:
    v = (valor or "").strip()
    if not v:
        return ""
    if len(v) <= 8:
        return "•" * len(v)
    return f"{v[:4]}••••••{v[-4:]}"


def _atualizar_env_vars(updates: dict):
    """Atualiza variáveis no arquivo .env preservando comentários e demais chaves, e atualiza os.environ."""
    env_path = os.path.join(BASE_DIR, ".env")
    linhas = []
    if os.path.exists(env_path):
        with open(env_path, "r", encoding="utf-8") as f:
            linhas = f.read().splitlines()

    chaves_restantes = dict(updates)
    novas_linhas = []
    for linha in linhas:
        stripped = linha.strip()
        if not stripped or stripped.startswith("#") or "=" not in stripped:
            novas_linhas.append(linha)
            continue
        k = stripped.split("=", 1)[0].strip()
        if k in chaves_restantes:
            val = str(chaves_restantes.pop(k)).replace("\r", "").replace("\n", "")
            novas_linhas.append(f"{k}={val}")
        else:
            novas_linhas.append(linha)

    for k, v in chaves_restantes.items():
        val = str(v).replace("\r", "").replace("\n", "")
        novas_linhas.append(f"{k}={val}")

    with open(env_path, "w", encoding="utf-8") as f:
        f.write("\n".join(novas_linhas) + "\n")

    for k, v in updates.items():
        os.environ[k] = str(v)


def _obter_chave_e_fonte_gemini(user_id: int):
    db_key = (get_config(user_id, "GEMINI_API_KEY") or "").strip()
    if db_key:
        return db_key, "db"
    env_key = (os.getenv("GEMINI_API_KEY") or "").strip()
    if env_key:
        return env_key, "env"
    return "", "none"


def _resumo_config_gemini(user_id: int):
    key, source = _obter_chave_e_fonte_gemini(user_id)
    modelo = _sanitizar_modelo_gemini(
        get_config(user_id, "GEMINI_MODEL") or os.getenv("GEMINI_MODEL") or DEFAULT_GEMINI_MODEL
    )
    return {
        "hasKey": bool(key),
        "keySource": source,
        "maskedKey": _mascarar_segredo(key),
        "model": modelo,
        "defaultModel": DEFAULT_GEMINI_MODEL,
        "modelosSugeridos": GEMINI_MODELOS_PADRAO,
    }


def _resumo_config_drive():
    st = status_drive()
    cred_path = get_credentials_path()
    token_path = get_token_path()
    tem_cred = os.path.exists(cred_path)
    tem_token = os.path.exists(token_path)

    cred_info = None
    if tem_cred:
        try:
            with open(cred_path, "r", encoding="utf-8") as f:
                raw = json.load(f)
            client_type = "installed" if "installed" in raw else ("web" if "web" in raw else "desconhecido")
            sec = raw.get("installed") or raw.get("web") or {}
            cred_info = {
                "clientType": client_type,
                "projectId": sec.get("project_id", ""),
                "clientIdMasked": _mascarar_segredo(sec.get("client_id", "")),
                "fileName": os.path.basename(cred_path),
            }
        except Exception:
            cred_info = {"clientType": "invalido", "projectId": "", "clientIdMasked": "", "fileName": os.path.basename(cred_path)}

    token_info = None
    if tem_token:
        try:
            with open(token_path, "r", encoding="utf-8") as f:
                td = json.load(f)
            token_info = {
                "scopes": td.get("scopes", []),
                "expiry": td.get("expiry", ""),
                "hasRefreshToken": bool(td.get("refresh_token")),
                "fileName": os.path.basename(token_path),
            }
        except Exception:
            token_info = {"scopes": [], "expiry": "", "hasRefreshToken": False, "fileName": os.path.basename(token_path)}

    return {
        "status": st.get("status", "nao_configurado"),
        "mensagem": st.get("mensagem", ""),
        "syncEnabled": is_sync_enabled(),
        "folderName": get_folder_name(),
        "hasCredentials": tem_cred,
        "credentialsInfo": cred_info,
        "hasToken": tem_token,
        "tokenInfo": token_info,
    }


def api_salvarChaveGemini(user, api_key):
    set_config(user["id"], "GEMINI_API_KEY", api_key.strip())
    return {"success": True, "message": "Chave da API Gemini guardada com segurança no banco local!"}


def api_chamarAssistenteIA(user, acao, texto_conteudo, categoria_atual):
    try:
        api_key, _ = _obter_chave_e_fonte_gemini(user["id"])
        if not api_key:
            return {
                "success": False,
                "needKey": True,
                "message": "Configure a sua chave da API do Google AI Studio na aba APIs & Integrações ou no arquivo .env.",
            }

        modelo = _sanitizar_modelo_gemini(
            get_config(user["id"], "GEMINI_MODEL") or os.getenv("GEMINI_MODEL") or DEFAULT_GEMINI_MODEL
        )

        prompt = ""
        if acao == "resumir":
            prompt = (
                "Crie um resumo executivo estruturado em HTML (use apenas tags <h3>, <p>, <ul>, <li>, <strong>, sem blocos markdown ```html) destacando os pontos principais do seguinte texto:\n\n"
                + texto_conteudo
            )
        elif acao == "topicos":
            prompt = (
                "Extraia os conceitos-chave, termos técnicos e ideias centrais em formato de lista de revisão em HTML (use <h3>, <ul>, <li>, <strong>, sem markdown ```html) a partir do seguinte texto:\n\n"
                + texto_conteudo
            )
        elif acao == "flashcards":
            prompt = (
                "A partir do texto abaixo, gere exatamente 4 flashcards de estudo com perguntas diretas e respostas claras. Retorne APENAS um JSON válido no formato [{\"frente\": \"Pergunta?\", \"verso\": \"Resposta\"}] sem nenhum texto adicional ou formatação markdown:\n\n"
                + texto_conteudo
            )

        url = f"https://generativelanguage.googleapis.com/v1beta/models/{modelo}:generateContent?key={api_key}"
        payload = {"contents": [{"parts": [{"text": prompt}]}]}

        resp = requests.post(url, json=payload, timeout=30)
        data = resp.json()

        if "error" in data:
            return {"success": False, "message": f"Erro na API Gemini: {data['error'].get('message', '')}"}

        resposta_texto = data["candidates"][0]["content"]["parts"][0]["text"]
        resposta_texto = re.sub(r"```(html|json)?", "", resposta_texto).replace("```", "").strip()

        if acao == "flashcards":
            cards = json.loads(resposta_texto)
            for c in cards:
                api_salvarFlashcard(
                    user,
                    {
                        "categoria": categoria_atual or "Geral",
                        "frente": c.get("frente", ""),
                        "verso": c.get("verso", ""),
                    },
                )
            return {
                "success": True,
                "isFlashcards": True,
                "message": f"{len(cards)} Flashcards foram gerados e adicionados automaticamente à sua aba de Flashcards!",
            }

        return {"success": True, "html": resposta_texto}
    except Exception as e:
        return {"success": False, "message": f"Erro ao processar com IA: {str(e)}"}


def api_getMidias(user, tipo=None, status=None):
    return get_todas_midias(user["id"], tipo, status)


def api_salvarMidia(user, dados):
    return salvar_midia_db(user["id"], dados)


def api_excluirMidia(user, mid):
    return excluir_midia_db(user["id"], mid)


def api_buscarMetadadosMidia(user, tipo, termo):
    return buscar_metadados_midia(tipo, termo)


def api_sincronizarGoogleCalendar(user):
    if not user["isAdmin"]:
        return {
            "success": False,
            "forbidden": True,
            "message": "Apenas o administrador pode sincronizar a Google Agenda do servidor.",
        }
    return sincronizar_tarefas_google_calendar(user["id"])


def api_getEventosGoogleCalendar(user):
    if not user["isAdmin"]:
        return []
    return obter_eventos_google_calendar()


def api_getHabitosDados(user):
    return get_habitos_dados(user["id"])


def api_salvarHabito(user, dados):
    return salvar_habito_db(user["id"], dados)


def api_alternarRegistroHabito(user, habito_id, data_str):
    return alternar_registro_habito_db(user["id"], habito_id, data_str)


def api_excluirHabito(user, habito_id):
    return excluir_habito_db(user["id"], habito_id)


def api_salvarMetaLeitura(user, meta):
    return salvar_meta_leitura_db(user["id"], meta)


def api_getGrafoConhecimento(user):
    return get_grafo_conhecimento(user["id"])


def obter_ip_rede_local():
    try:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.settimeout(0.5)
        s.connect(("8.8.8.8", 80))
        ip = s.getsockname()[0]
        s.close()
        return ip
    except Exception:
        return "127.0.0.1"


def api_getInfoRede(user=None):
    ip = obter_ip_rede_local()
    return {
        "ip": ip,
        "porta": 8000,
        "urlRede": f"http://{ip}:8000",
        "urlLocal": "http://127.0.0.1:8000",
    }


# ================= HANDLERS DE COMPARTILHAMENTO =================

def api_buscarUsuariosCompartilhamento(user, termo=""):
    return buscar_usuarios_compartilhamento_db(user["id"], termo)


def api_criarOuAtualizarCompartilhamento(user, dados):
    return salvar_compartilhamento_db(user["id"], dados)


def api_getCompartilhamentos(user, filtro=None):
    return listar_compartilhamentos_db(user["id"], filtro)


def api_atualizarPermissaoCompartilhamento(user, share_id, dados):
    return atualizar_compartilhamento_db(user["id"], share_id, dados)


def api_revogarCompartilhamento(user, share_id):
    return revogar_compartilhamento_db(user["id"], share_id)


def api_getCategoriasDono(user, owner_id):
    try:
        return obter_categorias_dono_db(user["id"], int(owner_id))
    except (ValueError, TypeError):
        return {"success": False, "categorias": [], "subcategorias": []}


HANDLERS = {
    "getDashboardData": api_getDashboardData,
    "getCategorias": api_getCategorias,
    "salvarCategoria": api_salvarCategoria,
    "editarCategoria": api_editarCategoria,
    "excluirCategoria": api_excluirCategoria,
    "getSubcategorias": api_getSubcategorias,
    "salvarSubcategoria": api_salvarSubcategoria,
    "editarSubcategoria": api_editarSubcategoria,
    "excluirSubcategoria": api_excluirSubcategoria,
    "getAnotacoes": api_getAnotacoes,
    "salvarAnotacao": api_salvarAnotacao,
    "excluirAnotacao": api_excluirAnotacao,
    "getTarefas": api_getTarefas,
    "salvarTarefa": api_salvarTarefa,
    "atualizarStatusTarefa": api_atualizarStatusTarefa,
    "atualizarEisenhowerTarefa": api_atualizarEisenhowerTarefa,
    "excluirTarefa": api_excluirTarefa,
    "getCursos": api_getCursos,
    "salvarCurso": api_salvarCurso,
    "excluirCurso": api_excluirCurso,
    "getFlashcards": api_getFlashcards,
    "salvarFlashcard": api_salvarFlashcard,
    "atualizarNivelFlashcard": api_atualizarNivelFlashcard,
    "excluirFlashcard": api_excluirFlashcard,
    "registrarSessaoPomodoro": api_registrarSessaoPomodoro,
    "uploadImagemEditor": api_uploadImagemEditor,
    "uploadArquivoDrive": api_uploadArquivoDrive,
    "salvarChaveGemini": api_salvarChaveGemini,
    "chamarAssistenteIA": api_chamarAssistenteIA,
    "getMidias": api_getMidias,
    "salvarMidia": api_salvarMidia,
    "excluirMidia": api_excluirMidia,
    "buscarMetadadosMidia": api_buscarMetadadosMidia,
    "sincronizarGoogleCalendar": api_sincronizarGoogleCalendar,
    "getEventosGoogleCalendar": api_getEventosGoogleCalendar,
    "getHabitosDados": api_getHabitosDados,
    "salvarHabito": api_salvarHabito,
    "alternarRegistroHabito": api_alternarRegistroHabito,
    "excluirHabito": api_excluirHabito,
    "salvarMetaLeitura": api_salvarMetaLeitura,
    "getGrafoConhecimento": api_getGrafoConhecimento,
    "getInfoRede": api_getInfoRede,
    "buscarUsuariosCompartilhamento": api_buscarUsuariosCompartilhamento,
    "criarOuAtualizarCompartilhamento": api_criarOuAtualizarCompartilhamento,
    "getCompartilhamentos": api_getCompartilhamentos,
    "atualizarPermissaoCompartilhamento": api_atualizarPermissaoCompartilhamento,
    "revogarCompartilhamento": api_revogarCompartilhamento,
    "getCategoriasDono": api_getCategoriasDono,
}


# ================= ROTAS PROTEGIDAS DE ARQUIVOS, IMPORTAÇÃO E BACKUP =================

@app.get("/uploads/{filename:path}")
async def servir_upload(filename: str, request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()

    uploads_real = os.path.realpath(UPLOADS_DIR)
    target_real = os.path.realpath(os.path.join(uploads_real, filename))
    if not target_real.startswith(uploads_real + os.sep):
        return JSONResponse(status_code=403, content={"error": "Acesso negado."})
    if not os.path.isfile(target_real):
        return JSONResponse(status_code=404, content={"error": "Arquivo não encontrado."})
    return FileResponse(target_real)


@app.post("/api/importarPlanilha")
async def importar_planilha(request: Request, arquivo: UploadFile = File(...)):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()

    try:
        nome_base = os.path.basename(arquivo.filename or "import.dat")
        nome = nome_base.lower()
        temp_path = os.path.join(BASE_DIR, f"temp_upload_{user['id']}_{nome_base}")
        with open(temp_path, "wb") as f:
            content = await arquivo.read()
            f.write(content)

        if nome.endswith(".xlsx"):
            resumo = importar_arquivo_xlsx(temp_path, user["id"])
        elif nome.endswith(".json"):
            resumo = importar_arquivo_json(temp_path, user["id"])
        else:
            if os.path.exists(temp_path):
                os.remove(temp_path)
            return {"success": False, "message": "Formato inválido. Envie um arquivo .xlsx ou .json."}

        if os.path.exists(temp_path):
            os.remove(temp_path)

        total = sum(resumo.values())
        msg = f"Importação concluída com sucesso! Total de {total} registos importados (Anotações: {resumo['anotacoes']}, Tarefas: {resumo['tarefas']}, Cursos: {resumo['cursos']}, Flashcards: {resumo['flashcards']}, Pomodoros: {resumo['pomodoro']}, Categorias: {resumo['categorias']})."
        return {"success": True, "message": msg, "resumo": resumo}
    except Exception as e:
        return {"success": False, "message": f"Erro ao importar: {str(e)}"}


@app.get("/api/exportarBackup")
async def exportar_backup(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()

    dados = exportar_todos_dados(user["id"])
    return JSONResponse(
        content=dados,
        headers={"Content-Disposition": f"attachment; filename=study_hub_backup_{datetime.now().strftime('%Y%m%d_%H%M%S')}.json"},
    )


@app.get("/api/statusDrive")
async def rota_status_drive(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()
    res = status_drive()
    res["isAdmin"] = user["isAdmin"]
    return JSONResponse(content=res)


@app.post("/api/sincronizarDrive")
async def rota_sincronizar_drive(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()
    if not user["isAdmin"]:
        return JSONResponse(
            status_code=403,
            content={"success": False, "message": "Apenas o administrador pode executar backup do servidor no Google Drive."},
        )
    res = enviar_backup_para_drive()
    return JSONResponse(content=res)


@app.post("/api/restaurarDrive")
async def rota_restaurar_drive(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()
    if not user["isAdmin"]:
        return JSONResponse(
            status_code=403,
            content={"success": False, "message": "Apenas o administrador pode restaurar backup do servidor do Google Drive."},
        )
    res = restaurar_backup_do_drive()
    return JSONResponse(content=res)


@app.get("/api/infoRede")
async def rota_info_rede(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()
    return JSONResponse(content=api_getInfoRede(user))


# ================= ROTAS DE CONFIGURAÇÃO DE APIs (AI STUDIO & GOOGLE DRIVE) =================

@app.get("/api/apis/config")
async def rota_get_apis_config(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()
    return JSONResponse(
        content={
            "gemini": _resumo_config_gemini(user["id"]),
            "drive": _resumo_config_drive(),
            "isAdmin": user["isAdmin"],
        }
    )


@app.post("/api/apis/gemini")
async def rota_salvar_apis_gemini(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()
    try:
        body = await request.json()
    except Exception:
        body = {}

    if body.get("clearKey"):
        set_config(user["id"], "GEMINI_API_KEY", "")
    elif isinstance(body.get("apiKey"), str) and body.get("apiKey").strip():
        set_config(user["id"], "GEMINI_API_KEY", body["apiKey"].strip())

    if isinstance(body.get("model"), str) and body.get("model").strip():
        modelo_limpo = _sanitizar_modelo_gemini(body["model"])
        set_config(user["id"], "GEMINI_MODEL", modelo_limpo)

    return JSONResponse(
        content={
            "success": True,
            "message": "Configurações do Google AI Studio salvas com sucesso!",
            "gemini": _resumo_config_gemini(user["id"]),
        }
    )


@app.post("/api/apis/gemini/modelos")
async def rota_listar_modelos_gemini(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()
    try:
        body = await request.json()
    except Exception:
        body = {}

    api_key = (body.get("apiKey") or "").strip() if isinstance(body, dict) else ""
    if not api_key:
        api_key, _ = _obter_chave_e_fonte_gemini(user["id"])
    if not api_key:
        return JSONResponse(
            content={
                "success": False,
                "modelos": GEMINI_MODELOS_PADRAO,
                "message": "Informe ou salve uma API Key do AI Studio para consultar os modelos disponíveis na sua conta.",
            }
        )

    try:
        url = f"https://generativelanguage.googleapis.com/v1beta/models?key={api_key}&pageSize=100"
        resp = requests.get(url, timeout=20)
        data = resp.json()
        if "error" in data:
            return JSONResponse(
                content={
                    "success": False,
                    "modelos": GEMINI_MODELOS_PADRAO,
                    "message": f"Erro ao consultar AI Studio: {data['error'].get('message', '')}",
                }
            )

        modelos = []
        for m in data.get("models", []):
            metodos = m.get("supportedGenerationMethods") or []
            if "generateContent" not in metodos:
                continue
            mid = (m.get("name") or "").replace("models/", "").strip()
            if not mid or "embedding" in mid or "aqa" in mid:
                continue
            modelos.append(
                {
                    "id": mid,
                    "name": m.get("displayName") or mid,
                    "description": (m.get("description") or "")[:120],
                }
            )

        modelos.sort(key=lambda x: (0 if x["id"].startswith("gemini-2.5") else (1 if x["id"].startswith("gemini-2") else 2), x["id"]))
        return JSONResponse(
            content={
                "success": True,
                "modelos": modelos or GEMINI_MODELOS_PADRAO,
                "message": f"{len(modelos)} modelos compatíveis carregados do Google AI Studio.",
            }
        )
    except Exception as e:
        return JSONResponse(
            content={
                "success": False,
                "modelos": GEMINI_MODELOS_PADRAO,
                "message": f"Falha ao listar modelos do AI Studio: {str(e)}",
            }
        )


@app.post("/api/apis/gemini/testar")
async def rota_testar_gemini(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()
    try:
        body = await request.json()
    except Exception:
        body = {}

    api_key = (body.get("apiKey") or "").strip() if isinstance(body, dict) else ""
    if not api_key:
        api_key, _ = _obter_chave_e_fonte_gemini(user["id"])
    if not api_key:
        return JSONResponse(
            content={"success": False, "message": "Nenhuma API Key configurada para testar."}
        )

    modelo_raw = (body.get("model") or "").strip() if isinstance(body, dict) else ""
    if not modelo_raw:
        modelo_raw = get_config(user["id"], "GEMINI_MODEL") or os.getenv("GEMINI_MODEL") or DEFAULT_GEMINI_MODEL
    modelo = _sanitizar_modelo_gemini(modelo_raw)

    t0 = time.time()
    try:
        url = f"https://generativelanguage.googleapis.com/v1beta/models/{modelo}:generateContent?key={api_key}"
        payload = {
            "contents": [{"parts": [{"text": "Responda apenas com a palavra OK."}]}],
            "generationConfig": {"maxOutputTokens": 16},
        }
        resp = requests.post(url, json=payload, timeout=25)
        data = resp.json()
        latencia_ms = int((time.time() - t0) * 1000)

        if "error" in data:
            return JSONResponse(
                content={
                    "success": False,
                    "model": modelo,
                    "latencyMs": latencia_ms,
                    "message": f"Erro na API Gemini ({modelo}): {data['error'].get('message', '')}",
                }
            )

        texto = (
            data.get("candidates", [{}])[0]
            .get("content", {})
            .get("parts", [{}])[0]
            .get("text", "")
            .strip()
        )
        return JSONResponse(
            content={
                "success": True,
                "model": modelo,
                "latencyMs": latencia_ms,
                "reply": texto or "OK",
                "message": f"Conexão confirmada com {modelo} ({latencia_ms} ms)!",
            }
        )
    except Exception as e:
        return JSONResponse(
            content={
                "success": False,
                "model": modelo,
                "message": f"Erro ao testar conexão com {modelo}: {str(e)}",
            }
        )


@app.post("/api/apis/drive/config")
async def rota_salvar_drive_config(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()
    if not user["isAdmin"]:
        return JSONResponse(
            status_code=403,
            content={"success": False, "message": "Apenas o administrador pode alterar as configurações da API do Google Drive."},
        )
    try:
        body = await request.json()
    except Exception:
        body = {}

    env_updates = {}
    if "syncEnabled" in body:
        env_updates["GOOGLE_DRIVE_SYNC_ENABLED"] = "true" if body.get("syncEnabled") else "false"
    if isinstance(body.get("folderName"), str) and body.get("folderName").strip():
        env_updates["GOOGLE_DRIVE_FOLDER_NAME"] = body["folderName"].strip()

    cred_raw = body.get("credentialsJson")
    if isinstance(cred_raw, str) and cred_raw.strip():
        try:
            parsed = json.loads(cred_raw)
        except Exception as e:
            return JSONResponse(
                status_code=400,
                content={"success": False, "message": f"JSON inválido em credentials.json: {str(e)}"},
            )
        sec = parsed.get("installed") or parsed.get("web") if isinstance(parsed, dict) else None
        if not isinstance(sec, dict) or not sec.get("client_id") or not sec.get("client_secret"):
            return JSONResponse(
                status_code=400,
                content={"success": False, "message": "credentials.json inválido: precisa conter a seção 'installed' ou 'web' com client_id e client_secret."},
            )
        cred_path = get_credentials_path()
        with open(cred_path, "w", encoding="utf-8") as f:
            json.dump(parsed, f, indent=2, ensure_ascii=False)

    if env_updates:
        _atualizar_env_vars(env_updates)

    return JSONResponse(
        content={
            "success": True,
            "message": "Configurações do Google Drive salvas com sucesso!",
            "drive": _resumo_config_drive(),
        }
    )


_OAUTH_PENDING_STATES = {}


def _limpar_estados_oauth_expirados():
    agora = time.time()
    expirados = [k for k, v in _OAUTH_PENDING_STATES.items() if agora - v.get("created_at", 0) > 900]
    for k in expirados:
        _OAUTH_PENDING_STATES.pop(k, None)


def _ler_client_secret_google():
    cred_path = get_credentials_path()
    if not os.path.exists(cred_path):
        return None, "Arquivo credentials.json não encontrado. Importe ou cole as credenciais OAuth acima e salve primeiro."
    try:
        with open(cred_path, "r", encoding="utf-8") as f:
            raw = json.load(f)
        is_web = "installed" not in raw and "web" in raw
        sec = raw.get("installed") or raw.get("web")
        if not isinstance(sec, dict) or not sec.get("client_id") or not sec.get("client_secret"):
            return None, "credentials.json inválido: precisa conter a seção 'installed' ou 'web' com client_id e client_secret."
        return {
            "client_id": sec["client_id"],
            "client_secret": sec["client_secret"],
            "auth_uri": sec.get("auth_uri") or "https://accounts.google.com/o/oauth2/auth",
            "token_uri": sec.get("token_uri") or "https://oauth2.googleapis.com/token",
            "redirect_uris": sec.get("redirect_uris") or [],
            "is_web": is_web,
        }, None
    except Exception as e:
        return None, f"Erro ao ler credentials.json: {str(e)}"


def _escolher_redirect_uri_google(origin: str, cs: dict):
    origin_clean = (origin or "").strip().rstrip("/")
    parsed = urlparse(origin_clean) if origin_clean else None
    host = (parsed.hostname or "").lower() if parsed else ""
    is_local = host in ("localhost", "127.0.0.1")

    callback_origin = f"{origin_clean}/api/apis/drive/callback" if origin_clean else ""
    if cs.get("is_web") and callback_origin and callback_origin in (cs.get("redirect_uris") or []):
        return callback_origin, True
    if is_local and callback_origin:
        return callback_origin, True
    porta = os.getenv("PORT", "8080").strip() or "8080"
    return f"http://localhost:{porta}/api/apis/drive/callback", False


def _trocar_codigo_oauth_google(code: str, redirect_uri: str):
    cs, err = _ler_client_secret_google()
    if err or not cs:
        return False, err or "credentials.json inválido."

    try:
        resp = requests.post(
            cs["token_uri"],
            data={
                "code": code,
                "client_id": cs["client_id"],
                "client_secret": cs["client_secret"],
                "redirect_uri": redirect_uri,
                "grant_type": "authorization_code",
            },
            timeout=25,
        )
        data = resp.json()
        if resp.status_code >= 400 or "access_token" not in data:
            detalhe = data.get("error_description") or data.get("error") or resp.text
            return False, f"Falha ao trocar código OAuth2 no Google: {detalhe}"

        expires_in = int(data.get("expires_in", 3600) or 3600)
        expiry_dt = datetime.now(timezone.utc) + timedelta(seconds=expires_in)
        token_data = {
            "token": data["access_token"],
            "refresh_token": data.get("refresh_token"),
            "token_uri": cs["token_uri"],
            "client_id": cs["client_id"],
            "client_secret": cs["client_secret"],
            "scopes": list(SCOPES),
            "universe_domain": "googleapis.com",
            "account": "",
            "expiry": expiry_dt.strftime("%Y-%m-%dT%H:%M:%S.%fZ"),
        }
        token_path = get_token_path()
        with open(token_path, "w", encoding="utf-8") as f:
            json.dump(token_data, f, indent=2, ensure_ascii=False)
        return True, "Google Drive e Google Calendar autorizados com sucesso!"
    except Exception as e:
        return False, f"Erro ao concluir autorização OAuth2: {str(e)}"


@app.post("/api/apis/drive/autorizar")
async def rota_autorizar_drive(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()
    if not user["isAdmin"]:
        return JSONResponse(
            status_code=403,
            content={"success": False, "message": "Apenas o administrador pode autorizar a conta do Google Drive."},
        )
    try:
        body = await request.json()
    except Exception:
        body = {}

    cs, err = _ler_client_secret_google()
    if err or not cs:
        return JSONResponse(content={"success": False, "message": err, "drive": _resumo_config_drive()})

    origin = (body.get("origin") or "").strip() if isinstance(body, dict) else ""
    redirect_uri, is_auto_callback = _escolher_redirect_uri_google(origin, cs)

    _limpar_estados_oauth_expirados()
    state = secrets.token_urlsafe(24)
    _OAUTH_PENDING_STATES[state] = {
        "redirect_uri": redirect_uri,
        "created_at": time.time(),
    }

    params = urlencode(
        {
            "client_id": cs["client_id"],
            "redirect_uri": redirect_uri,
            "response_type": "code",
            "scope": " ".join(SCOPES),
            "access_type": "offline",
            "prompt": "consent",
            "state": state,
        }
    )
    auth_url = f"{cs['auth_uri']}?{params}"

    return JSONResponse(
        content={
            "success": True,
            "authUrl": auth_url,
            "state": state,
            "redirectUri": redirect_uri,
            "isAutoCallback": is_auto_callback,
            "message": "Link de autorização gerado! Conclua o login na aba aberta no seu navegador.",
        }
    )


@app.get("/api/apis/drive/callback", response_class=HTMLResponse)
async def rota_callback_drive(request: Request):
    _limpar_estados_oauth_expirados()
    code = (request.query_params.get("code") or "").strip()
    state = (request.query_params.get("state") or "").strip()
    erro_google = (request.query_params.get("error") or "").strip()

    if erro_google:
        return HTMLResponse(
            content=f"<html><body style='font-family:sans-serif;text-align:center;padding:40px;background:#F6F3EC;color:#1C1917'><h2>Autorização cancelada</h2><p>O Google retornou: {erro_google}</p></body></html>",
            status_code=400,
        )

    pending = _OAUTH_PENDING_STATES.pop(state, None) if state else None
    if not code or not pending:
        return HTMLResponse(
            content="<html><body style='font-family:sans-serif;text-align:center;padding:40px;background:#F6F3EC;color:#1C1917'><h2>Sessão OAuth inválida ou expirada</h2><p>Volte ao Study Hub e clique em <b>Autorizar / Reconectar</b> novamente.</p></body></html>",
            status_code=400,
        )

    ok, msg = _trocar_codigo_oauth_google(code, pending["redirect_uri"])
    if not ok:
        return HTMLResponse(
            content=f"<html><body style='font-family:sans-serif;text-align:center;padding:40px;background:#F6F3EC;color:#1C1917'><h2>Erro na autorização</h2><p>{msg}</p></body></html>",
            status_code=400,
        )

    return HTMLResponse(
        content="""<!DOCTYPE html><html lang="pt"><head><meta charset="UTF-8"><title>Study Hub — Google Conectado</title></head>
        <body style="font-family:system-ui,-apple-system,sans-serif;background:#F6F3EC;color:#1C1917;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0;padding:24px;">
          <div style="background:#FFFEFB;border:1px solid #E4DFD3;border-radius:16px;padding:32px;max-width:420px;text-align:center;box-shadow:0 8px 24px rgba(28,25,23,0.08);">
            <div style="font-size:36px;margin-bottom:10px;">✅</div>
            <h2 style="margin:0 0 8px;font-size:20px;">Google Drive &amp; Agenda conectados!</h2>
            <p style="margin:0 0 18px;font-size:14px;color:#57534E;">A autorização foi concluída com sucesso. Você já pode fechar esta aba e voltar ao Study Hub.</p>
            <button onclick="window.close()" style="background:#B84B28;color:#FFFEFB;border:none;border-radius:10px;padding:10px 18px;font-weight:600;cursor:pointer;">Fechar aba</button>
          </div>
          <script>try { if (window.opener) window.opener.postMessage({ type: 'study_hub_drive_oauth_ok' }, '*'); } catch(e) {}</script>
        </body></html>"""
    )


@app.post("/api/apis/drive/concluir")
async def rota_concluir_drive(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()
    if not user["isAdmin"]:
        return JSONResponse(
            status_code=403,
            content={"success": False, "message": "Apenas o administrador pode concluir a autorização do Google Drive."},
        )
    try:
        body = await request.json()
    except Exception:
        body = {}

    raw = (body.get("codeOrUrl") or "").strip() if isinstance(body, dict) else ""
    state_in = (body.get("state") or "").strip() if isinstance(body, dict) else ""
    if not raw:
        return JSONResponse(
            status_code=400,
            content={"success": False, "message": "Cole a URL completa de redirecionamento ou o código retornado pelo Google."},
        )

    code = raw
    state_found = state_in
    if "code=" in raw:
        qs = parse_qs(urlparse(raw).query if "://" in raw else raw.lstrip("?"))
        code = (qs.get("code") or [""])[0].strip()
        if qs.get("state"):
            state_found = qs["state"][0].strip()

    if not code:
        return JSONResponse(
            status_code=400,
            content={"success": False, "message": "Não foi possível encontrar o parâmetro 'code' no texto colado."},
        )

    _limpar_estados_oauth_expirados()
    pending = _OAUTH_PENDING_STATES.pop(state_found, None) if state_found else None
    porta = os.getenv("PORT", "8080").strip() or "8080"
    redirect_uri = pending["redirect_uri"] if pending else f"http://localhost:{porta}/api/apis/drive/callback"

    ok, msg = _trocar_codigo_oauth_google(code, redirect_uri)
    return JSONResponse(
        content={
            "success": ok,
            "message": msg,
            "drive": _resumo_config_drive(),
        }
    )


@app.post("/api/apis/drive/desconectar")
async def rota_desconectar_drive(request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()
    if not user["isAdmin"]:
        return JSONResponse(
            status_code=403,
            content={"success": False, "message": "Apenas o administrador pode desconectar o Google Drive."},
        )
    try:
        body = await request.json()
    except Exception:
        body = {}

    token_path = get_token_path()
    if os.path.exists(token_path):
        try:
            os.remove(token_path)
        except Exception as e:
            return JSONResponse(
                content={"success": False, "message": f"Erro ao remover token.json: {str(e)}", "drive": _resumo_config_drive()}
            )

    if isinstance(body, dict) and body.get("removerCredenciais"):
        cred_path = get_credentials_path()
        if os.path.exists(cred_path):
            try:
                os.remove(cred_path)
            except Exception as e:
                return JSONResponse(
                    content={"success": False, "message": f"Token removido, mas erro ao remover credentials.json: {str(e)}", "drive": _resumo_config_drive()}
                )

    return JSONResponse(
        content={
            "success": True,
            "message": "Sessão do Google Drive desconectada com sucesso.",
            "drive": _resumo_config_drive(),
        }
    )


@app.post("/api/{func_name}")
async def generic_api_endpoint(func_name: str, request: Request):
    user = obter_usuario_request(request)
    if not user:
        return _nao_autenticado_response()

    if func_name not in HANDLERS:
        return JSONResponse(status_code=404, content={"error": f"Função '{func_name}' não encontrada."})

    try:
        body = await request.json()
        args = body if isinstance(body, list) else [body]
    except Exception:
        args = []

    func = HANDLERS[func_name]
    try:
        res = func(user, *args)
        if isinstance(res, dict) and res.get("forbidden"):
            return JSONResponse(status_code=403, content=res)
        return JSONResponse(content=res)
    except Exception as e:
        return JSONResponse(status_code=500, content={"error": str(e), "success": False, "message": str(e)})


PUBLIC_STATIC_FILES = {
    "favicon.svg": "image/svg+xml",
    "favicon.ico": "image/x-icon",
    "apple-touch-icon.png": "image/png",
    "icon-192.png": "image/png",
    "icon-512.png": "image/png",
    "manifest.webmanifest": "application/manifest+json",
    "notion_ink.css": "text/css; charset=utf-8",
    "ink_engine.js": "application/javascript; charset=utf-8",
    "notion_editor.js": "application/javascript; charset=utf-8",
}


def _servir_estatico_publico(filename: str):
    media_type = PUBLIC_STATIC_FILES.get(filename)
    if not media_type:
        return JSONResponse(status_code=404, content={"error": "Arquivo não encontrado."})
    target = os.path.join(STATIC_DIR, filename)
    if not os.path.isfile(target):
        return JSONResponse(status_code=404, content={"error": "Arquivo não encontrado."})
    return FileResponse(
        target,
        media_type=media_type,
        headers={"Cache-Control": "public, max-age=86400"},
    )


@app.get("/favicon.ico")
async def favicon_ico():
    return _servir_estatico_publico("favicon.ico")


@app.get("/favicon.svg")
async def favicon_svg():
    return _servir_estatico_publico("favicon.svg")


@app.get("/apple-touch-icon.png")
async def apple_touch_icon():
    return _servir_estatico_publico("apple-touch-icon.png")


@app.get("/manifest.webmanifest")
async def manifest_webmanifest():
    return _servir_estatico_publico("manifest.webmanifest")


@app.get("/static/{filename}")
async def servir_static_publico(filename: str):
    return _servir_estatico_publico(filename)


# Rota principal para a aplicação
@app.get("/", response_class=HTMLResponse)
async def home():
    index_path = os.path.join(STATIC_DIR, "index.html")
    if not os.path.exists(index_path):
        index_path = os.path.join(BASE_DIR, "Index.html")
    with open(index_path, "r", encoding="utf-8") as f:
        return HTMLResponse(content=f.read())
