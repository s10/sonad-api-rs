"""Turn the English-Estonian dictionary of EKI into two lookup lists.

usage: uv run data/build_dictionary.py ies_xml.txt

Download ies_xml.txt from https://arhiiv.eki.ee/litsents/vaba/dl.cgi?D=ies
Every line of a list is a word and its translations, separated by tabs.
"""

import re
import sys
from collections import defaultdict
from html import unescape
from pathlib import Path

HEADWORD = re.compile(r"<i:m [^>]*>(.*?)</i:m>")
TRANSLATION = re.compile(r"<i:x>(.*?)</i:x>")
OTHER_ENTRY = re.compile(r"<i:mvt[^>]*>(.*?)</i:mvt>")
NOTE = re.compile(r"\([^)]*\)?")
NOTES_IN_FRONT = re.compile(r"(\([^)]*\)\s*)*")
ITEM = re.compile(r"(?:\([^)]*\)?|[^;,(])+")


def texts(pattern, line):
    return [" ".join(unescape(text).split()) for text in pattern.findall(line)]


def read_entries(file):
    entries = defaultdict(list)
    for line in file.read_text(encoding="utf-8").splitlines():
        items = [item.strip() for text in texts(TRANSLATION, line) for item in ITEM.findall(text)]
        items = [item for item in items if item]
        for headword in texts(HEADWORD, line):
            entries[headword].append((items, texts(OTHER_ENTRY, line)))
    return entries


def translations(headword, entries, visited=()):
    if headword in visited:
        return
    for items, other_entries in entries.get(headword, []):
        yield from items
        if not items:
            for other in other_entries:
                yield from translations(other, entries, (*visited, headword))


def reverse(english):
    estonian = defaultdict(dict)
    for headword in sorted(english, key=str.lower):
        for item in english[headword]:
            word = " ".join(NOTE.sub("", item).split())
            if not any(map(str.isalnum, word)):
                continue
            in_front = NOTES_IN_FRONT.match(item).group()
            behind = item[len(in_front) :]
            estonian[word][" ".join([*NOTE.findall(in_front), headword, *NOTE.findall(behind)])] = None
    return estonian


def write(file, entries):
    lines = ("\t".join([word, *items]) for word, items in sorted(entries.items()) if items)
    file.write_text("\n".join(lines) + "\n", encoding="utf-8")


entries = read_entries(Path(sys.argv[1]))
english = {headword: list(dict.fromkeys(translations(headword, entries))) for headword in entries}
folder = Path(__file__).parent
write(folder / "en-et.tsv", english)
write(folder / "et-en.tsv", reverse(english))
