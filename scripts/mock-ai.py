#!/usr/bin/env python3
"""Serve a synthetic OpenAI-compatible stream on loopback for desktop QA."""

import json
import re
import time
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class MockModel(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != "/v1/models":
            self.send_error(HTTPStatus.NOT_FOUND)
            return
        if self.headers.get("Authorization") != "Bearer scholarflow-fixture":
            self.send_error(HTTPStatus.UNAUTHORIZED)
            return
        body = json.dumps({"data": [{"id": "fixture-chat"}, {"id": "fixture-long"}]}).encode()
        self.send_response(HTTPStatus.OK)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            self.send_error(HTTPStatus.NOT_FOUND)
            return
        if self.headers.get("Authorization") != "Bearer scholarflow-fixture":
            self.send_error(HTTPStatus.UNAUTHORIZED)
            return
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if not 0 < length <= 64 * 1024:
                raise ValueError("invalid body length")
            request = json.loads(self.rfile.read(length))
            prompt = request["messages"][0]["content"]
            if request["model"] not in {"fixture-chat", "fixture-long"} or request["stream"] is not True:
                raise ValueError("invalid model or stream mode")
        except (ValueError, KeyError, TypeError, IndexError):
            self.send_error(HTTPStatus.BAD_REQUEST)
            return
        if prompt == "/rate-limit":
            self.send_error(HTTPStatus.TOO_MANY_REQUESTS)
            return
        self.send_response(HTTPStatus.OK)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()
        try:
            if prompt == "/slow":
                time.sleep(5)
            chunks = self.chunks(prompt)
            for chunk in chunks:
                self.event({"choices": [{"delta": {"content": chunk}}]})
                time.sleep(0.15)
            self.event({"choices": [], "usage": {"prompt_tokens": 8, "completion_tokens": 4}})
            self.wfile.write(b"data: [DONE]\n\n")
        except (BrokenPipeError, ConnectionResetError):
            pass

    def event(self, payload):
        self.wfile.write(f"data: {json.dumps(payload, ensure_ascii=False)}\n\n".encode())
        self.wfile.flush()

    def chunks(self, prompt):
        if prompt == "Reply with OK.":
            return ["OK"]
        if "\n\n{" in prompt:
            source = json.loads(prompt.split("\n\n", 1)[-1])
            if "searchQuestion" in source:
                question = source["searchQuestion"]
                terms = ["average displacement error", "ADE", "average point-wise distance"] if "位移误差" in question \
                    else ["vortex-induced vibration", "riser", "lock-in"]
                print("模拟英文检索词已生成", flush=True)
                return [json.dumps({"terms": terms}, ensure_ascii=False)]
            if "lines" in source:
                if any(re.search(r"reference entry|^references\.?$|g\(x\) =|^(?:50|25) Hz$",
                                 line["text"], re.I) for line in source["lines"]):
                    return ["受保护文字意外进入模拟翻译请求"]
                labels = {"Sampling frequency": "采样频率", "Prediction error": "预测误差",
                          "Experiment name": "实验名称", "Vortex oscillation": "涡流振荡",
                          "The flexible steel riser was instrumented.": "为钢立管布设了仪器。"}
                result = {}
                for line in source["lines"]:
                    digits = re.findall(r"\d+(?:[.,]\d+)*", line["text"])
                    result[line["id"]] = labels.get(line["text"], "模拟译文" + (" " + " ".join(digits) if digits else ""))
                print(f"模拟版式翻译：{len(result)} 个已筛选的文字块", flush=True)
                return [json.dumps(result, ensure_ascii=False)]
            if "passages" in source and "fields" in source:
                fields = {}
                for name, passage in zip(source["fields"][:2], source["passages"][::-1]):
                    quote = " ".join(passage["text"].split())[:44].rstrip()
                    if "Tidal" in passage["text"]:
                        quote = "A sentence that is not in the document"  # exercises rejection in batch runs
                    fields[name] = {"value": f"模拟提取（第 {passage['page']} 页）", "passage": passage["id"], "quote": quote}
                return [json.dumps({"fields": fields}, ensure_ascii=False)]
            if "passages" in source:
                passage = source["passages"][0]
                quote = " ".join(passage["text"].split())[:44].rstrip()
                if "平均位移误差衡量" in source["question"]:
                    evidence = "ADE measures the average point-wise distance"
                    if passage["page"] != 17 or evidence not in passage["text"]:
                        return [json.dumps({"answer": "目标证据未排在首位。", "citations": []}, ensure_ascii=False)]
                    quote = evidence
                    print("模拟问答：英文证据第 17 页排第一", flush=True)
                if source["question"].startswith("/unverified"):
                    quote = "不存在于模拟样本文档中的引用。"
                answer = {"answer": f"这是基于第 {passage['page']} 页的模拟整篇问答结果。",
                          "citations": [{"passage": passage["id"], "quote": quote}]}
                return [json.dumps(answer, ensure_ascii=False)]
            if "question" in source:
                quote = " ".join(source["excerpt"].split())[:44].rstrip()
                if source["question"] == "/unverified":
                    quote = "不存在于模拟样本文档中的引用。"
                return [json.dumps({"answer": "这是模拟问答结果。", "quote": quote}, ensure_ascii=False)]
            if "fields" in source:
                quote = " ".join(source["excerpt"].split())[:44].rstrip()
                return [json.dumps({"fields": {source["fields"][0]: "模拟提取字段"}, "quote": quote}, ensure_ascii=False)]
            return ["模拟译文。"]
        return ["模拟模型", "流式输出。"]

    def log_message(self, *_):
        pass


if __name__ == "__main__":
    with ThreadingHTTPServer(("127.0.0.1", 0), MockModel) as server:
        print(f"http://127.0.0.1:{server.server_port}/v1", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
