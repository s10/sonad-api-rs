# English-Estonian dictionary

- `en-et.tsv`: English words with their Estonian translations
- `et-en.tsv`: the same data from Estonian to English

Each line is a word and its translations, separated by tabs. Both files come from the [English-Estonian dictionary](https://arhiiv.eki.ee/litsents/) of the Institute of the Estonian Language (2017), which is free to use. To build them again, [download `ies_xml.txt`](https://arhiiv.eki.ee/litsents/vaba/dl.cgi?D=ies) and run:

```sh
uv run data/build_dictionary.py ies_xml.txt
```
