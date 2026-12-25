# sonad-api

An Estonian dictionary API and MCP server on top of [Ekilex](https://ekilex.ee), the dictionary system of the Institute of the Estonian Language (EKI). It is a Rust rewrite of the v2 API of [NoorKaru/sonad-api](https://github.com/NoorKaru/sonad-api).

The rewrite is in progress. The server answers `/v2/{word}` for Estonian words and `/v2/{word}?lg=en` for English words. The other routes and the MCP server are not there yet.

## Run

The server needs an Ekilex API key.

```sh
EKILEX_API_KEY=<key> cargo run
curl http://127.0.0.1:8083/v2/maja
curl 'http://127.0.0.1:8083/v2/house?lg=en'
```

Or in a container:

```sh
docker build -t sonad-api .
docker run --rm -e EKILEX_API_KEY=<key> -p 127.0.0.1:8083:8083 -v sonad-api-cache:/data sonad-api
```

The responses of Ekilex are kept in a SQLite file, in the container under `/data`. The server uses a response for 7 days and then asks Ekilex again. If Ekilex is down, it uses the old response.

On the internet, run the server behind a proxy, and set `CLIENT_IP_SOURCE` to the header in which the proxy sends the client address. Without that setting, all users of the proxy share one limit of 60 requests per minute.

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
