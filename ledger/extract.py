"""LLM ledger pass over narrative pages: exceptions, obligations, dates, guidance and key numbers, each with a
verbatim quote. Statement pages are skipped (the table pass covers them). Resumable; failed pages are recorded.

uv run python -m ledger extract --pages data/pages.demo.jsonl --out data/facts.llm.jsonl
"""
import json
import re
import sys
import time
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Callable

from contracts.validate import validate_obj
from ledger.tables import doc_meta, statement_type
from ledger.units import fact_quantity

FACT_OFFSET = 1000  # fact_ids f1–f999 belong to the table pass on the same page
PAGE_CHARS = 8000  # ~2.4k tokens: page + prompt + output fit one 4,096-token llama-server slot
MAX_FACTS = 4  # decode-bound (~90 output tokens a fact at ~216 tok/s over 8 slots): few, short facts
MIN_CHARS = 200
# Exhibit indexes, signature pages and officer certifications carry no analyst facts.
BOILERPLATE = re.compile(r"^\s*(SIGNATURES|EXHIBIT INDEX|INDEX TO EXHIBITS|Exhibit\s+(No\.|Number|\d+(\.\d+)?)\s*$|CERTIFICATION|.*\bPursuant to 18 U\.S\.C\. Section 1350)", re.I | re.M)

SYSTEM = (
    "You build a fact ledger from one page of a company filing. Extract at most 4 facts that matter to an analyst: "
    "figures with their period, dates and deadlines, obligations, guidance, and especially exceptions and conditions "
    "(unless, except, notwithstanding, subject to). For each fact give: kind, metric (what it is about, a short noun "
    "phrase), value exactly as written, period (e.g. FY2022, 2023-06-30) or null, qualifier and qualifier_text when "
    "the fact carries a condition, and quote: a short span copied verbatim from the page that states the fact. "
    "Skip boilerplate, page headers and table of contents. Return an empty list if the page has no such facts."
)

SCHEMA = {"type": "object", "required": ["facts"], "properties": {"facts": {"type": "array", "maxItems": MAX_FACTS, "items": {
    "type": "object", "required": ["kind", "metric", "value", "period", "qualifier", "qualifier_text", "quote"],
    "properties": {
        "kind": {"enum": ["number", "date", "obligation", "exception", "definition", "statement"]},
        "metric": {"type": "string", "maxLength": 60},
        "value": {"type": "string", "maxLength": 60},
        "period": {"type": ["string", "null"]},
        "qualifier": {"enum": ["none", "unless", "except", "notwithstanding", "subject_to", "other"]},
        "qualifier_text": {"type": ["string", "null"], "maxLength": 100},
        "quote": {"type": "string", "maxLength": 100},
    }}}}}

Chat = Callable[[list[dict]], str]


def _ws(s: str) -> str:
    return re.sub(r"\s+", " ", s).strip().lower()


def quote_ok(quote: str, text: str) -> bool:
    q = _ws(quote)
    return len(q) >= 8 and q in _ws(text)


def wants(page: dict) -> bool:
    head = "\n".join(page["text"].split("\n")[:6])
    return len(page["text"].strip()) >= MIN_CHARS and statement_type(page["text"]) is None and not BOILERPLATE.search(head)


def _messages(page: dict) -> list[dict]:
    title = page.get("doc_title") or page["doc_id"]
    return [{"role": "system", "content": SYSTEM},
            {"role": "user", "content": f"Filing: {title}\nPage: {page['page_id']}\n\n{page['text'][:PAGE_CHARS]}"}]


def guessed_column(period: str | None, quote: str) -> bool:
    """A quote that is a row of several figures with none of the period's years: the year was guessed from a column."""
    if not period:
        return False
    years = {m.group(0) for m in re.finditer(r"(?:19|20)\d\d", period)}
    years |= {m.group(1)[:2] + m.group(2) for m in re.finditer(r"((?:19|20)\d\d)[-–/](\d\d)\b", period)}
    if any(y in quote for y in years):
        return False
    return len(re.findall(r"\d[\d,]{2,}", quote)) >= 2


def page_facts(page: dict, chat: Chat) -> list[dict] | None:
    """Facts for one page, or None when the model failed twice (invalid JSON or a transport error)."""
    entity, _ = doc_meta(page.get("doc_title") or page["doc_id"])
    for _ in range(2):
        try:
            raw = json.loads(chat(_messages(page)))["facts"]
            break
        except Exception:  # retry once on invalid JSON / timeout, then record the page as failed
            continue
    else:
        return None
    out = []
    for r in raw:
        if not quote_ok(r.get("quote", ""), page["text"]):
            continue  # an invented quote means an unsupported fact
        if guessed_column(r.get("period"), r["quote"]):
            continue  # table rows belong to the table pass, which reads the column headers
        q = fact_quantity(r["kind"], r["value"], page["text"])  # "₹1,250 crore" -> 12500000000 INR; dates stay None
        f = {
            "fact_id": f"{page['page_id']}:f{FACT_OFFSET + len(out) + 1}",
            "page_id": page["page_id"],
            "doc_id": page["doc_id"],
            "kind": r["kind"],
            "entity": entity,
            "metric": r["metric"],
            "value": r["value"],
            "value_num": q.value if q else None,
            "unit": q.unit if q else None,
            "period": r.get("period"),
            "qualifier": r.get("qualifier") or "none",
            "qualifier_text": r.get("qualifier_text"),
            "quote": r["quote"],
        }
        validate_obj(f, "facts")
        out.append(f)
    return out


def llama_chat(url: str = "http://127.0.0.1:8080") -> Chat:
    def chat(messages: list[dict]) -> str:
        body = {"messages": messages, "temperature": 0, "max_tokens": 700,
                "response_format": {"type": "json_schema", "json_schema": {"name": "facts", "schema": SCHEMA}}}
        req = urllib.request.Request(f"{url}/v1/chat/completions", json.dumps(body).encode(), {"content-type": "application/json"})
        with urllib.request.urlopen(req, timeout=120) as r:
            return json.load(r)["choices"][0]["message"]["content"]
    return chat


def run(pages: Path, out: Path, failed: Path, chat: Chat, workers: int = 4) -> None:
    # Pages read so far: those with facts, plus every page logged as read (zero-fact pages included).
    seen = out.with_name(out.name + ".seen")
    done = {json.loads(l)["page_id"] for l in out.open(encoding="utf-8")} if out.exists() else set()
    done |= set(seen.read_text().split()) if seen.exists() else set()
    todo = [p for p in map(json.loads, pages.open(encoding="utf-8")) if wants(p)]
    retry = set(failed.read_text().split()) if failed.exists() else set()
    todo = [p for p in todo if p["page_id"] not in done or p["page_id"] in retry]
    t0, n_facts, bad = time.perf_counter(), 0, []
    with out.open("a", encoding="utf-8") as dst, seen.open("a") as log, ThreadPoolExecutor(workers) as ex:
        for k, (page, facts) in enumerate(zip(todo, ex.map(lambda p: page_facts(p, chat), todo)), 1):
            # Progress for `veritas add`, which parses this exact shape.
            print(f"[{k}/{len(todo)}] {page['page_id']}: {len(facts or [])} facts", file=sys.stderr, flush=True)
            if facts is None:
                bad.append(page["page_id"])
                continue
            for f in facts:
                dst.write(json.dumps(f, ensure_ascii=False) + "\n")
            n_facts += len(facts)
            dst.flush()
            log.write(page["page_id"] + "\n")
            log.flush()
    failed.write_text("".join(f"{p}\n" for p in bad))
    print(f"{n_facts} facts from {len(todo) - len(bad)}/{len(todo)} pages ({len(bad)} failed) in {time.perf_counter() - t0:.0f}s",
          file=sys.stderr)
