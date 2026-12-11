"""Make an original Zotero-format QA library in a new directory."""

import argparse
import runpy
import sqlite3
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    directory = args.directory.resolve()
    if not directory.is_relative_to(ROOT):
        parser.error("directory must be inside the ScholarFlow project")
    directory.mkdir()
    with sqlite3.connect(directory / "zotero.sqlite") as connection:
        connection.executescript((ROOT / "fixtures/zotero-source.sql").read_text(encoding="utf-8"))
    pdf = directory / "storage/STORAGE1/paper.pdf"
    pdf.parent.mkdir(parents=True)
    create_pdf = runpy.run_path(str(ROOT / "scripts/make-fixtures.py"))["create_pdf"]
    create_pdf(pdf, "A synthesized study - Zotero migration sample")
    print(directory / "zotero.sqlite")


if __name__ == "__main__":
    main()
