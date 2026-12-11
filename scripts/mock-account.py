#!/usr/bin/env python3
"""In-memory loopback stand-in for the ScholarFlow account server.

Implements docs/api/account-sync-v1.md closely enough for GUI checks. It is not
a server implementation: no persistence, no real password hashing, no limits.

    python3 -I scripts/mock-account.py [port]          # default 53370
    MOCK_ACCESS_TTL=20 python3 -I scripts/mock-account.py  # short access tokens
"""

import hashlib
import json
import os
import re
import secrets
import sys
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

ACCESS_TTL = int(os.environ.get("MOCK_ACCESS_TTL", "900"))
LOCK = threading.Lock()
USERS = {}      # email -> {id, password, displayName}
DEVICES = {}    # (email, device id) -> device dict
SESSIONS = {}   # access token -> {email, device, expires}
REFRESH = {}    # refresh token -> access token
USED = set()    # rotated-out refresh tokens
LIBRARIES = {}  # library id -> {owner, name, createdAt}
OBJECTS = []    # [library, key, bytes]; index + 1 = seq
BLOBS = {}      # (library, sha) -> bytes


def now():
    return int(time.time() * 1000)


def log(*parts):
    print(time.strftime("%H:%M:%S"), *parts, flush=True)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def reply(self, status, body=None, content_type="application/json"):
        data = b"" if body is None else body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def error(self, status, code, message):
        log("ERROR", status, code, self.command, self.path)
        self.reply(status, {"error": {"code": code, "message": message}})

    def body(self):
        length = int(self.headers.get("Content-Length") or 0)
        return self.rfile.read(length)

    def session_json(self, email, device_id):
        access, refresh = secrets.token_urlsafe(32), secrets.token_urlsafe(32)
        SESSIONS[access] = {"email": email, "device": device_id, "expires": time.time() + ACCESS_TTL}
        REFRESH[refresh] = access
        device = DEVICES[(email, device_id)]
        device["lastSeenAt"] = now()
        user = USERS[email]
        return {
            "accessToken": access, "accessExpiresAt": now() + ACCESS_TTL * 1000,
            "refreshToken": refresh, "refreshExpiresAt": now() + 60 * 86400 * 1000,
            "user": {"id": user["id"], "email": email, "displayName": user["displayName"]},
            "device": dict(device, current=True),
        }

    def handle_any(self):
        url = urlsplit(self.path)
        if not url.path.startswith("/api/v1/"):
            return self.error(404, "not_found", "接口不存在。")
        parts = url.path[len("/api/v1/"):].split("/")
        method = self.command
        if method == "GET" and parts == ["status"]:
            log("STATUS", self.path)
            return self.reply(200, {"service": "scholarflow-sync", "apiVersion": 1})
        with LOCK:
            if method == "POST" and parts == ["auth", "register"]:
                value = json.loads(self.body())
                email = value["email"].strip().lower()
                if email in USERS:
                    return self.error(409, "email_taken", "该邮箱已注册。")
                if len(value["password"]) < 10:
                    return self.error(400, "invalid_request", "密码至少需要 10 个字符。")
                USERS[email] = {"id": str(uuid.uuid4()), "password": value["password"],
                                "displayName": value.get("displayName", "")}
                log("REGISTER", email)
                return self.reply(201, {"user": {"id": USERS[email]["id"], "email": email,
                                                 "displayName": USERS[email]["displayName"]}})
            if method == "POST" and parts == ["auth", "login"]:
                value = json.loads(self.body())
                email = value["email"].strip().lower()
                if USERS.get(email, {}).get("password") != value["password"]:
                    return self.error(401, "unauthorized", "邮箱或密码不正确。")
                info = value["device"]
                key = (email, info["id"])
                if DEVICES.get(key, {}).get("revokedAt"):
                    return self.error(403, "device_revoked", "此设备已被撤销。")
                DEVICES.setdefault(key, {"id": info["id"], "createdAt": now(), "revokedAt": None})
                DEVICES[key].update(name=info["name"], platform=info["platform"])
                log("LOGIN", email, info["name"])
                return self.reply(200, self.session_json(email, info["id"]))
            if method == "POST" and parts == ["auth", "refresh"]:
                token = json.loads(self.body())["refreshToken"]
                if token in USED:
                    log("REFRESH REUSE: revoking sessions")
                    SESSIONS.clear()
                    return self.error(401, "unauthorized", "登录已失效，请重新登录。")
                access = REFRESH.pop(token, None)
                old = SESSIONS.pop(access, None) if access else None
                if not old:
                    return self.error(401, "unauthorized", "登录已失效，请重新登录。")
                USED.add(token)
                log("REFRESH", old["email"])
                return self.reply(200, self.session_json(old["email"], old["device"]))

            auth = self.headers.get("Authorization", "")
            session = SESSIONS.get(auth.removeprefix("Bearer "))
            if not session:
                return self.error(401, "unauthorized", "登录已失效，请重新登录。")
            email, device_id = session["email"], session["device"]
            if DEVICES[(email, device_id)]["revokedAt"]:
                return self.error(403, "device_revoked", "此设备已被撤销。")
            if session["expires"] < time.time():
                return self.error(401, "token_expired", "登录已过期。")
            DEVICES[(email, device_id)]["lastSeenAt"] = now()

            if method == "POST" and parts == ["auth", "logout"]:
                SESSIONS.pop(auth.removeprefix("Bearer "), None)
                log("LOGOUT", email)
                return self.reply(204)
            if method == "GET" and parts == ["devices"]:
                devices = [dict(d, current=(d["id"] == device_id))
                           for (owner, _), d in DEVICES.items() if owner == email]
                return self.reply(200, {"devices": devices})
            if method == "DELETE" and len(parts) == 2 and parts[0] == "devices":
                device = DEVICES.get((email, parts[1]))
                if not device:
                    return self.error(404, "not_found", "设备不存在。")
                device["revokedAt"] = now()
                for token, value in list(SESSIONS.items()):
                    if value["email"] == email and value["device"] == parts[1]:
                        del SESSIONS[token]
                log("REVOKE", email, device["name"])
                return self.reply(204)
            if len(parts) >= 2 and parts[0] == "libraries":
                library = parts[1]
                if method == "PUT" and len(parts) == 2:
                    owner = LIBRARIES.get(library, {}).get("owner")
                    if owner and owner != email:
                        return self.error(403, "forbidden", "无权访问该文献库。")
                    self.body()
                    if owner:
                        return self.reply(200, {})
                    LIBRARIES[library] = {"owner": email, "createdAt": now()}
                    log("LIBRARY", library)
                    return self.reply(201, {})
                if LIBRARIES.get(library, {}).get("owner") != email:
                    return self.error(403, "forbidden", "无权访问该文献库。")
                return self.library(method, library, parts[2:], parse_qs(url.query), device_id)
        return self.error(404, "not_found", "接口不存在。")

    def library(self, method, library, rest, query, device_id):
        if method == "GET" and rest == ["objects"]:
            prefix = query.get("prefix", [""])[0]
            after = int(query.get("after", ["0"])[0])
            limit = min(int(query.get("limit", ["1000"])[0]), 1000)
            rows = [(i + 1, key, data) for i, (lib, key, data) in enumerate(OBJECTS)
                    if i + 1 > after and lib == library and key.startswith(prefix)]
            page = rows[:limit]
            return self.reply(200, {"objects": [{"key": k, "seq": s, "size": len(d)} for s, k, d in page],
                                    "next": page[-1][0] if len(rows) > limit else None})
        if len(rest) == 2 and rest[0] == "objects":
            key = rest[1]
            found = next((d for lib, k, d in OBJECTS if lib == library and k == key), None)
            if method == "GET":
                return self.reply(200, found, "application/json") if found is not None \
                    else self.error(404, "not_found", "同步包不存在。")
            if method == "PUT":
                data = self.body()
                if not re.fullmatch(r"metadata-[a-z0-9.-]+", key) or \
                        not key.startswith(f"metadata-{library}-{device_id}-"):
                    return self.error(403, "forbidden", "设备只能发布自己的同步包。")
                if found is not None:
                    return self.error(412, "already_exists", "同步包已存在。")
                OBJECTS.append([library, key, data])
                log("PUBLISH", key[-50:])
                return self.reply(201, {})
        if len(rest) == 2 and rest[0] == "blobs":
            sha = rest[1]
            if method == "PUT":
                data = self.body()
                if hashlib.sha256(data).hexdigest() != sha:
                    return self.error(422, "hash_mismatch", "PDF 内容与哈希不符。")
                existed = (library, sha) in BLOBS
                BLOBS[(library, sha)] = data
                log("BLOB", sha[:12], len(data), "bytes")
                return self.reply(200 if existed else 201, {})
            if method == "GET":
                data = BLOBS.get((library, sha))
                return self.reply(200, data, "application/pdf") if data is not None \
                    else self.error(404, "not_found", "PDF 不存在。")
        return self.error(404, "not_found", "接口不存在。")

    do_GET = do_POST = do_PUT = do_DELETE = handle_any


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 53370
    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    log(f"mock account server on http://127.0.0.1:{port} (access TTL {ACCESS_TTL}s)")
    server.serve_forever()
