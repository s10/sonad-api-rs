# Recorded Ekilex data

Each folder holds one word, with its name in ASCII letters (`aitah` is "aitäh"):

- `details.json`: the `word/details` responses of [Ekilex](https://ekilex.ee), recorded on 2026-12-25 and cut down to the fields in `src/ekilex/wire.rs` and the `id` of each form
- `paradigms.json` (only for `aitah`): the `paradigm/details` responses for the same words, with the names of the recordings
- `expected.json`: what the TypeScript mapper of [NoorKaru/sonad-api](https://github.com/NoorKaru/sonad-api/pull/22) makes of them

The data is from the [Institute of the Estonian Language](https://eki.ee), licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
