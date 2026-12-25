# sonad-api

An Estonian dictionary API and MCP server on top of [Ekilex](https://ekilex.ee), the dictionary system of the Institute of the Estonian Language (EKI). It is a Rust rewrite of the v2 API of [NoorKaru/sonad-api](https://github.com/NoorKaru/sonad-api).

| Address | Answer |
|---|---|
| `/v2/{word}` | the entries of an Estonian word as JSON |
| `/v2/{word}?lg=en` | the same for an English word |
| `/v2/ascii/{word}` | the main facts as a text table, also with `?lg=en` |
| `/v2/etymology/{word}` | the origin of an Estonian word as JSON |
| `/mcp` | an MCP server, so that language models can use the dictionary |

## Run

The server needs an Ekilex API key. On a Mac with Apple silicon:

```sh
curl -L https://github.com/s10/sonad-api-rs/releases/latest/download/sonad-api-aarch64-apple-darwin.tar.gz | tar -xz
EKILEX_API_KEY=<key> sonad-api-aarch64-apple-darwin/sonad-api
```

The program is not notarised by Apple. If you download it with a browser, macOS refuses to start it until you run `xattr -d com.apple.quarantine sonad-api-aarch64-apple-darwin/sonad-api`.

In a container, on Linux with an x86-64 processor:

```sh
docker run --rm -e EKILEX_API_KEY=<key> -p 127.0.0.1:8083:8083 -v sonad-api-cache:/data ghcr.io/s10/sonad-api-rs
```

Or run it from the source code with `EKILEX_API_KEY=<key> cargo run --release`, or build your own image with `docker build -t sonad-api .`.

Then ask for a word:

```sh
curl http://127.0.0.1:8083/v2/maja
curl 'http://127.0.0.1:8083/v2/house?lg=en'
curl http://127.0.0.1:8083/v2/ascii/maja
curl http://127.0.0.1:8083/v2/etymology/maja
```

To use the dictionary in Claude Code:

```sh
claude mcp add --transport http estonian http://127.0.0.1:8083/mcp
```

The responses of Ekilex are kept in the SQLite file `~/.local/share/sonad-api-rs/cache.sqlite`, in the container under `/data`. The server uses a response for 7 days and then asks Ekilex again. If Ekilex is down, it uses the old response.

On the internet, run the server behind a proxy, and set `CLIENT_IP_SOURCE` to the header in which the proxy sends the client address. Without that setting, all users of the proxy share one limit of 60 requests per minute. For MCP, also set `MCP_ALLOWED_HOSTS` to the host name of the server, and let the proxy pass on the original `Host` header. `/mcp` refuses all other host names.

A second, internal server listens on port 9083. `/healthz` answers `ok` while the server runs. `/metrics` tells Prometheus how many requests came in, how long they took, and whether the responses of Ekilex came from the cache. Do not open this port to the internet.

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
- word origins: the [etymological dictionary](https://arhiiv.eki.ee/dict/ety/), © 2012 its authors and EKI, read from the website for each word
- translations: the [English-Estonian dictionary](https://arhiiv.eki.ee/litsents/) (2017), free to use

## Licence

The code is under the [MIT licence](LICENSE). Each release contains the licences of the libraries in `THIRD_PARTY_LICENSES.html`, with links to their source code, and those of the Rust standard library in `THIRD_PARTY_LICENSES_RUST_STD.html`.
