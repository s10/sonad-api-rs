# sonad-api

An Estonian dictionary API and MCP server on top of [Ekilex](https://ekilex.ee), the dictionary system of the Institute of the Estonian Language (EKI). It is a Rust rewrite of the v2 API of [NoorKaru/sonad-api](https://github.com/NoorKaru/sonad-api).

The rewrite is in progress. The server answers `/healthz`; the dictionary routes and the MCP server are not there yet.

## Run

```sh
cargo run
curl http://127.0.0.1:9083/healthz
```

Or in a container:

```sh
docker build -t sonad-api .
docker run --rm -p 127.0.0.1:9083:9083 sonad-api
```

Settings come from environment variables. `.env.example` lists them; the server does not read `.env` files itself.

## Check a change

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Data sources

All dictionary data comes from the [Institute of the Estonian Language](https://eki.ee) and is licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) unless noted:

- words, forms and meanings: [Ekilex](https://ekilex.ee)
- recordings of word forms: [Sõnaveeb](https://sonaveeb.ee)
- translations: the [English-Estonian dictionary](https://arhiiv.eki.ee/litsents/) (2017), free to use

## Licence

The code is under the [MIT licence](LICENSE).
