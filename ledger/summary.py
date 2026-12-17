"""Map-reduce summary built from the fact ledger (not from retrieved chunks), each bullet verified against its pages.

uv run python -m ledger summarise --facts data/facts.jsonl --contradictions data/contradictions.jsonl --out data/summary.json
"""
import datetime
import json
import re
import subprocess
import sys
import tempfile
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Callable

from contracts.validate import validate_obj
from ledger.extract import FACT_OFFSET
from ledger.tables import ALIASES

Chat = Callable[..., str]
CANONICAL = {name for name, _ in ALIASES}
MAX_STATEMENT_FACTS = 50
MAX_FACTS = 80  # ~25 tokens a line: the prompt stays inside one 4,096-token slot
MAX_BULLETS = 6

DOC_SYSTEM = (
    "You summarise one company filing for an analyst, using only the ledger facts given. Write at most 6 bullets: "
    "the headline figures (revenue, income, cash flow, capital expenditure, balance sheet) and any exceptions, "
    "conditions or obligations. Keep numbers, units, periods and qualifiers exactly as in the facts. Each bullet cites "
    "the fact_ids it uses."
)
CORPUS_SYSTEM = (
    "You write an overview of a collection of company filings from per-filing summary bullets. Write at most 8 bullets "
    "on what stands out across companies and years. Keep numbers exactly as written. Each bullet cites the bullet ids it uses."
)


def _schema(id_key: str, ids: list[str], max_items: int) -> dict:
    return {"type": "object", "required": ["bullets"], "properties": {"bullets": {"type": "array", "maxItems": max_items, "items": {
        "type": "object", "required": ["text", id_key], "properties": {
            "text": {"type": "string", "maxLength": 300},
            id_key: {"type": "array", "minItems": 1, "items": {"enum": ids}}}}}}}


def _pages(fact_ids: list[str]) -> list[str]:
    return list(dict.fromkeys(f.rsplit(":", 1)[0] for f in fact_ids))


def _year(period: str | None) -> int | None:
    m = re.search(r"(?:19|20)\d{2}", period or "")
    return int(m.group()) if m else None


def _narrative(f: dict) -> bool:
    return int(f["fact_id"].rsplit(":f", 1)[1]) > FACT_OFFSET


def select_facts(facts: list[dict]) -> list[dict]:
    """The filing's own-year headline statement rows, then narrative facts (conditions first)."""
    years = [y for f in facts if not _narrative(f) and (y := _year(f.get("period")))]
    own = max(years, default=None)
    stmt = [f for f in facts if not _narrative(f) and f["metric"].split(" | ")[0] in CANONICAL and _year(f.get("period")) == own]
    stmt = list({f["metric"].split(" | ")[0]: f for f in reversed(stmt)}.values())[::-1]  # first row per metric
    narr = sorted((f for f in facts if _narrative(f)), key=lambda f: f.get("qualifier", "none") == "none")
    picked = stmt[:MAX_STATEMENT_FACTS]
    return picked + narr[: MAX_FACTS - len(picked)]


def _line(f: dict) -> str:
    q = f" | {f['qualifier']}: {f['qualifier_text']}" if f.get("qualifier", "none") != "none" and f.get("qualifier_text") else ""
    # The value as written, then its normalised form, as the runtime's ledger rows show it: "1,577 (= 1577000000 USD)".
    v, u = f.get("value_num"), f.get("unit")
    num = f" (= {int(v) if float(v).is_integer() else v} {u})" if v is not None and u else ""
    return f"[{f['fact_id']}] {f['kind']} | {f['metric']} | {f['value']}{num} | {f.get('period') or '-'}{q}"


def summarise_doc(chat: Chat, doc_id: str, title: str, facts: list[dict]) -> dict:
    picked = select_facts(facts)
    known = {f["fact_id"] for f in picked}
    bullets = []
    if picked:
        out = json.loads(chat([{"role": "system", "content": DOC_SYSTEM},
                               {"role": "user", "content": f"Filing: {title}\n\n" + "\n".join(map(_line, picked))}],
                              _schema("fact_ids", sorted(known), MAX_BULLETS), 1600))  # fact-id lists push replies past 700 tokens, cutting the JSON off
        for b in out["bullets"]:
            ids = [i for i in b.get("fact_ids", []) if i in known]
            if ids and len(ids) == len(b.get("fact_ids", [])):  # a bullet citing an unknown fact is dropped whole
                bullets.append({"text": b["text"], "fact_ids": ids, "page_ids": _pages(ids)})
    return {"doc_id": doc_id, "title": title, "bullets": bullets}


def summarise_corpus(chat: Chat, docs: list[dict], contradictions: list[dict]) -> dict:
    bullets = []
    pool = {f"b{i}": b for i, b in enumerate(b for d in docs for b in d["bullets"][:2])}
    if pool:
        lines = "\n".join(f"[{k}] {b['text']}" for k, b in pool.items())
        out = json.loads(chat([{"role": "system", "content": CORPUS_SYSTEM}, {"role": "user", "content": lines}],
                              _schema("bullet_ids", list(pool), 8), 1600))
        for b in out["bullets"]:
            ids = [i for i in b.get("bullet_ids", []) if i in pool]  # model output: skip malformed bullets
            fids = list(dict.fromkeys(f for i in ids for f in pool[i]["fact_ids"]))
            if fids:
                bullets.append({"text": b["text"], "fact_ids": fids, "page_ids": _pages(fids)})
    for c in contradictions:
        k = c["key"]
        label = k["metric"].split(" | ")[-2] if " | " in k["metric"] else k["metric"]
        bullets.append({"text": f"{k['entity']} filings disagree on {label} for {k.get('period')}: {c.get('note', '')}.",
                        "fact_ids": c["fact_ids"], "page_ids": _pages(c["fact_ids"]), "conflict": True})
    return {"title": "Across all filings", "bullets": bullets}


def assemble(corpus: dict, docs: list[dict], page_count: int, fact_count: int) -> dict:
    return {"generated_at": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
            "page_count": page_count, "fact_count": fact_count, "corpus": corpus, "documents": docs}


def verify_bullets(s: dict, veritas_bin: str = "target/release/veritas", index: str = "data/index") -> dict:
    """Runs `veritas verify` over every bullet; without the binary every bullet is `unverified`."""
    every = s["corpus"]["bullets"] + [b for d in s["documents"] for b in d["bullets"]]
    for b in every:
        b["verdict"] = "unverified"
        b.pop("score", None)
    # No single page states a disagreement, so conflict bullets are never sent to the verifier.
    bullets = [b for b in every if not b.get("conflict")]
    try:
        with tempfile.TemporaryDirectory() as d:
            src, dst = Path(d) / "claims.jsonl", Path(d) / "verdicts.jsonl"
            src.write_text("".join(json.dumps({"text": b["text"], "page_ids": b["page_ids"]}) + "\n" for b in bullets))
            subprocess.run([veritas_bin, "--index", index, "verify", "--in", str(src), "--out", str(dst)], check=True, capture_output=True)
            for b, v in zip(bullets, map(json.loads, dst.open(encoding="utf-8"))):
                b["verdict"], b["score"] = v.get("verdict", "unverified"), v.get("score", 0.0)
    except (OSError, subprocess.CalledProcessError) as e:
        print(f"warning: verifier unavailable ({e}); bullets marked unverified", file=sys.stderr)
    return s


def llama_json(url: str = "http://127.0.0.1:8080") -> Chat:
    def chat(messages: list[dict], schema: dict, max_tokens: int = 700) -> str:
        body = {"messages": messages, "temperature": 0, "max_tokens": max_tokens,
                "response_format": {"type": "json_schema", "json_schema": {"name": "out", "schema": schema}}}
        req = urllib.request.Request(f"{url}/v1/chat/completions", json.dumps(body).encode(), {"content-type": "application/json"})
        with urllib.request.urlopen(req, timeout=180) as r:
            return json.load(r)["choices"][0]["message"]["content"]
    return chat


def run(facts_path: Path, contradictions_path: Path | None, pages_path: Path, out: Path, chat: Chat, workers: int = 4,
        veritas_bin: str = "target/release/veritas", index: str = "data/index") -> dict:
    by_doc: dict[str, list[dict]] = {}
    for f in map(json.loads, facts_path.open(encoding="utf-8")):
        by_doc.setdefault(f["doc_id"], []).append(f)
    titles, page_count = {}, 0
    for p in map(json.loads, pages_path.open(encoding="utf-8")):
        titles.setdefault(p["doc_id"], p.get("doc_title") or p["doc_id"])
        page_count += 1
    contra = [json.loads(l) for l in contradictions_path.open(encoding="utf-8")] if contradictions_path and contradictions_path.exists() else []

    def one(doc_id: str) -> dict:
        try:
            return summarise_doc(chat, doc_id, titles.get(doc_id, doc_id), by_doc[doc_id])
        except Exception as e:  # one failed filing must not sink the summary
            print(f"summary failed for {doc_id}: {e}", file=sys.stderr)
            return {"doc_id": doc_id, "title": titles.get(doc_id, doc_id), "bullets": []}

    with ThreadPoolExecutor(workers) as ex:
        docs = list(ex.map(one, sorted(by_doc)))
    s = assemble(summarise_corpus(chat, docs, contra), docs, page_count, sum(map(len, by_doc.values())))
    s = verify_bullets(s, veritas_bin, index)
    validate_obj(s, "summary")
    out.write_text(json.dumps(s, ensure_ascii=False, indent=1), encoding="utf-8")
    return s
