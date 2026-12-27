#!/usr/bin/env python3
"""Writes crates/trop/assets/lyrics_models.json: the translation models the app
downloads, with their sizes and checksums, from Mozilla's list of the newest ones.

    python3 packaging/lyrics_models.py

With a folder, it also downloads every model there (about 900 MB), under the
paths the app asks for, to serve from another address (`HOST` in translator.rs):

    python3 packaging/lyrics_models.py FOLDER
"""

import hashlib
import json
import pathlib
import sys
import urllib.request

RECORDS = (
    "https://firefox.settings.services.mozilla.com/v1/buckets/main"
    "/collections/translations-models-v2/records"
)
HOST = "https://firefox-settings-attachments.cdn.mozilla.net/"
# English is one side of every model. The format is the one fxtranslate reads.
LANGUAGES = "ar zh-Hans zh-Hant nl fr de hi id it ja ko pl pt ru es th tr uk vi".split()
FORMAT = 3
OUT = pathlib.Path(__file__).parent.parent / "crates/trop/assets/lyrics_models.json"


def version(record):
    """(3, 1) for "3.1"; None for an alpha or another format."""
    parts = record["version"].split(".")
    if not all(part.isdigit() for part in parts) or int(parts[0]) != FORMAT:
        return None
    return tuple(map(int, parts))


def file(record):
    attachment = record["attachment"]
    return {
        "path": attachment["location"],
        "bytes": attachment["size"],
        "packed": attachment["hash"],
        "sha256": record["decompressedHash"],
    }


def model(records, source, target):
    pair = [
        r
        for r in records
        if (r["sourceLanguage"], r["targetLanguage"]) == (source, target) and version(r)
    ]
    newest = max((r for r in pair if r["fileType"] == "model"), key=version)
    # A model reads only the vocabularies of its own version.
    own = {r["fileType"]: r for r in pair if r["version"] == newest["version"]}
    names = ["vocab"] if "vocab" in own else ["srcvocab", "trgvocab"]
    return {"model": file(newest), "vocabs": [file(own[name]) for name in names]}


def main():
    with urllib.request.urlopen(RECORDS, timeout=60) as answer:
        records = json.load(answer)["data"]
    models = {}
    for language in LANGUAGES:
        models[f"{language}-en"] = model(records, language, "en")
        models[f"en-{language}"] = model(records, "en", language)
    OUT.write_text(json.dumps(models, indent=1) + "\n")
    files = [f for m in models.values() for f in [m["model"], *m["vocabs"]]]
    print(f"{len(models)} models, {sum(f['bytes'] for f in files) / 1e6:.0f} MB")
    for wanted in files if len(sys.argv) > 1 else []:
        path = pathlib.Path(sys.argv[1]) / wanted["path"]
        if path.exists():
            continue
        with urllib.request.urlopen(HOST + wanted["path"], timeout=60) as answer:
            data = answer.read()
        if hashlib.sha256(data).hexdigest() != wanted["packed"]:
            sys.exit(f"{wanted['path']} doesn't match its checksum")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)


if __name__ == "__main__":
    main()
