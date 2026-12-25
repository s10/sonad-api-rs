# English-Estonian dictionary

- `en-et.tsv`: English words with their Estonian translations
- `et-en.tsv`: the same data from Estonian to English

Each line is a word and its translations, separated by tabs. The lines are sorted by the bytes of the word, because the server searches the files without loading them into a table. Both files come from the [English-Estonian dictionary](https://arhiiv.eki.ee/litsents/) of the Institute of the Estonian Language (2017), which is free to use. To build them again, [download `ies_xml.txt`](https://arhiiv.eki.ee/litsents/vaba/dl.cgi?D=ies) and run:

```sh
uv run data/build_dictionary.py ies_xml.txt
```
