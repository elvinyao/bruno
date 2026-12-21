//! QA B13b: cURL import against Bruno's JS `utils/curl` (parse-curl,
//! curl-to-json, getRequestFromCurlCommand). The expected values were
//! recorded by running the repo's JS parser under node with its
//! dependencies stubbed (shell-quote's parse algorithm, query-string,
//! cookie; Node's own `url`); that harness passes 73 of the 74 JS spec
//! cases (the other one needs jsonc-parser's formatter).
use super::import::Imported;
use bruno_files::{Document, MultipartValue};

struct C {
    cmd: &'static str,
    /// `None`: Bruno finds no request (Invalid cURL command).
    url: Option<&'static str>,
    method: &'static str,
    headers: &'static [(&'static str, &'static str)],
    mode: &'static str,
    body: &'static str,
    form: &'static [(&'static str, &'static str)],
    /// name, is file, value
    multipart: &'static [(&'static str, bool, &'static str)],
    binary: &'static [(&'static str, &'static str)],
    auth: Option<(&'static str, &'static str, &'static str)>,
}

const N: C = C {
    cmd: "",
    url: None,
    method: "",
    headers: &[],
    mode: "",
    body: "",
    form: &[],
    multipart: &[],
    binary: &[],
    auth: None,
};

/// Commands where the Rust port gives what Bruno gives.
const CORPUS: &[C] = &[
    C { cmd: "curl 'https://api.github.com/repos/usebruno/bruno/issues?state=open&per_page=30' \\\n  -H 'accept: application/vnd.github+json' \\\n  -H 'accept-language: en-US,en;q=0.9,ja;q=0.8' \\\n  -H 'cookie: _octo=GH1.1.123; logged_in=no' \\\n  -H 'sec-ch-ua: \"Chromium\";v=\"124\", \"Google Chrome\";v=\"124\", \"Not-A.Brand\";v=\"99\"' \\\n  -H 'user-agent: Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36' \\\n  --compressed", url: Some("https://api.github.com/repos/usebruno/bruno/issues?state=open&per_page=30"), method: "GET", headers: &[("accept", "application/vnd.github+json"), ("accept-language", "en-US,en;q=0.9,ja;q=0.8"), ("cookie", "_octo=GH1.1.123; logged_in=no"), ("sec-ch-ua", "\"Chromium\";v=\"124\", \"Google Chrome\";v=\"124\", \"Not-A.Brand\";v=\"99\""), ("user-agent", "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36"), ("Accept-Encoding", "deflate, gzip")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://www.example.com/api/graphql' \\\n  -H 'content-type: application/json' \\\n  -H 'origin: https://www.example.com' \\\n  --data-raw '{\"operationName\":\"Q\",\"variables\":{\"id\":\"1\"},\"query\":\"query Q($id: ID!) { node(id: $id) { id } }\"}' \\\n  --compressed", url: Some("https://www.example.com/api/graphql"), method: "POST", headers: &[("content-type", "application/json"), ("origin", "https://www.example.com"), ("Accept-Encoding", "deflate, gzip")], mode: "json", body: "{\"operationName\":\"Q\",\"variables\":{\"id\":\"1\"},\"query\":\"query Q($id: ID!) { node(id: $id) { id } }\"}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/login' \\\n  -H 'content-type: application/x-www-form-urlencoded' \\\n  --data-raw 'username=alice%40example.com&password=p%40ss+word&remember=on'", url: Some("https://example.com/login"), method: "POST", headers: &[("content-type", "application/x-www-form-urlencoded")], mode: "formUrlEncoded", body: "", form: &[("username", "alice@example.com"), ("password", "p@ss word"), ("remember", "on")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/api' -H 'content-type: application/json' --data-raw $'{\"text\":\"it\\'s a\\nmultiline\"}'", url: Some("https://example.com/api"), method: "POST", headers: &[("content-type", "application/json")], mode: "json", body: "{\"text\":\"it's a\nmultiline\"}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl $'https://example.com/a?q=caf\\u00e9' -H $'X-Tab: a\\tb'", url: Some("https://example.com/a?q=café"), method: "GET", headers: &[("X-Tab", "a\tb")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://developer.mozilla.org/api/v1/whoami' -H 'User-Agent: Mozilla/5.0 (X11; Linux x86_64; rv:126.0) Gecko/20100101 Firefox/126.0' -H 'Accept: */*' -H 'Accept-Language: en-US,en;q=0.5' -H 'Accept-Encoding: gzip, deflate, br, zstd' -H 'Referer: https://developer.mozilla.org/en-US/' -H 'Connection: keep-alive' -H 'Sec-Fetch-Dest: empty' -H 'TE: trailers'", url: Some("https://developer.mozilla.org/api/v1/whoami"), method: "GET", headers: &[("User-Agent", "Mozilla/5.0 (X11; Linux x86_64; rv:126.0) Gecko/20100101 Firefox/126.0"), ("Accept", "*/*"), ("Accept-Language", "en-US,en;q=0.5"), ("Accept-Encoding", "gzip, deflate, br, zstd"), ("Referer", "https://developer.mozilla.org/en-US/"), ("Connection", "keep-alive"), ("Sec-Fetch-Dest", "empty"), ("TE", "trailers")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/upload' -X POST -H 'Content-Type: application/json' --data-raw '{\"a\":[1,2,{\"b\":null}],\"c\":\"\\u3042\"}'", url: Some("https://example.com/upload"), method: "POST", headers: &[("Content-Type", "application/json")], mode: "json", body: "{\"a\":[1,2,{\"b\":null}],\"c\":\"あ\"}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/form -d a=1 -d b=2 -d 'c=three four'", url: Some("https://example.com/form"), method: "POST", headers: &[], mode: "formUrlEncoded", body: "", form: &[("a", "1"), ("b", "2"), ("c", "three four")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/form -d 'tag=a&tag=b' -d tag=c", url: Some("https://example.com/form"), method: "POST", headers: &[], mode: "formUrlEncoded", body: "", form: &[("tag", "a"), ("tag", "b"), ("tag", "c")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --data-urlencode 'comment=hello world' --data-urlencode \"x=a&b\" https://example.com/post", url: Some("https://example.com/post"), method: "POST", headers: &[], mode: "formUrlEncoded", body: "", form: &[("comment", "hello world"), ("x", "a"), ("b", "")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -G https://example.com/search -d q=rust -d page=2", url: Some("https://example.com/search?q=rust&page=2"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -G 'https://example.com/search?lang=en' --data-urlencode 'q=a b'", url: Some("https://example.com/search?lang=en&q=a%20b"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --get --data 'x=1' https://example.com/s?", url: Some("https://example.com/s?x=1"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -F 'name=Alice' -F 'avatar=@/home/alice/me.png' https://example.com/profile", url: Some("https://example.com/profile"), method: "POST", headers: &[("Content-Type", "multipart/form-data")], mode: "multipartForm", body: "", form: &[], multipart: &[("name", false, "Alice"), ("avatar", true, "/home/alice/me.png")], binary: &[], auth: None },
    C { cmd: "curl -F 'file=@report.pdf;type=application/pdf' -F 'meta={\"a\":1};type=application/json' https://example.com/up", url: Some("https://example.com/up"), method: "POST", headers: &[("Content-Type", "multipart/form-data")], mode: "multipartForm", body: "", form: &[], multipart: &[("file", true, "report.pdf;type=application/pdf"), ("meta", false, "{\"a\":1};type=application/json")], binary: &[], auth: None },
    C { cmd: "curl -F \"doc=@\\\"/tmp/a b.txt\\\"\" https://example.com/up", url: Some("https://example.com/up"), method: "POST", headers: &[("Content-Type", "multipart/form-data")], mode: "multipartForm", body: "", form: &[], multipart: &[("doc", true, "/tmp/a b.txt")], binary: &[], auth: None },
    C { cmd: "curl -X PUT -F a=b https://example.com/up", url: Some("https://example.com/up"), method: "POST", headers: &[("Content-Type", "multipart/form-data")], mode: "multipartForm", body: "", form: &[], multipart: &[("a", false, "b")], binary: &[], auth: None },
    C { cmd: "curl -b 'session=abc123; theme=dark' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("Cookie", "session=abc123; theme=dark")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -b 'a=1' --cookie 'b=\"two\"' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("Cookie", "a=1; b=\"two\"")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -b cookies.txt https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("Cookie", "cookies.txt")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -A 'MyAgent/1.0' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("User-Agent", "MyAgent/1.0")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -w '%{http_code}' -s -o /dev/null https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --url https://example.com/via-url -H 'X: 1'", url: Some("https://example.com/via-url"), method: "GET", headers: &[("X", "1")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'X: 1' --url 'https://example.com/a?b=c'", url: Some("https://example.com/a?b=c"), method: "GET", headers: &[("X", "1")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -I https://example.com/", url: Some("https://example.com/"), method: "HEAD", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --head https://example.com/ -d x=1", url: Some("https://example.com/"), method: "POST", headers: &[], mode: "formUrlEncoded", body: "", form: &[("x", "1")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -X HEAD -d a https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[], mode: "formUrlEncoded", body: "", form: &[("a", "")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -XPOST https://example.com/x -d '{}' -H 'Content-Type: application/json'", url: Some("https://example.com/x"), method: "POST", headers: &[("Content-Type", "application/json")], mode: "json", body: "{}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -X patch https://example.com/x", url: Some("https://example.com/x"), method: "PATCH", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --request DELETE https://example.com/items/1", url: Some("https://example.com/items/1"), method: "DELETE", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --json '{\"a\":1}' https://example.com/j", url: Some("https://example.com/j"), method: "POST", headers: &[("Content-Type", "application/json")], mode: "json", body: "{\"a\":1}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -X PUT --json '{\"a\":1}' https://example.com/j", url: Some("https://example.com/j"), method: "PUT", headers: &[("Content-Type", "application/json")], mode: "json", body: "{\"a\":1}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --json '[1,2]' -d 'x=1' https://example.com/j", url: Some("https://example.com/j"), method: "POST", headers: &[("Content-Type", "application/json")], mode: "json", body: "[1,2]&x=1", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -u alice:s3cr3t https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: Some(("basic", "alice", "s3cr3t")) },
    C { cmd: "curl -u alice https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: Some(("basic", "alice", "")) },
    C { cmd: "curl --digest -u bob:pw https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: Some(("digest", "bob", "pw")) },
    C { cmd: "curl --ntlm --user 'DOMAIN\\bob:pw' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: Some(("ntlm", "DOMAIN\\bob", "pw")) },
    C { cmd: "curl -u ':token' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: Some(("basic", "", "token")) },
    C { cmd: "curl -k https://self-signed.local/", url: Some("https://self-signed.local/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl example.com", url: Some("https://example.com"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl example.com/path?x=1", url: Some("https://example.com/path?x=1"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl localhost:8080/api", url: Some("https://localhost:8080/api"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl http://localhost:3000/api/users", url: Some("http://localhost:3000/api/users"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl http://127.0.0.1:8000/", url: Some("http://127.0.0.1:8000/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://EXAMPLE.com/Path?Q=1'", url: Some("https://example.com/Path?Q=1"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com'", url: Some("https://example.com"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/'", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com?x=1'", url: Some("https://example.com/?x=1"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/a b'", url: Some("https://example.com/a%20b"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/a#frag'", url: Some("https://example.com/a#frag"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/日本語?q=東京'", url: Some("https://example.com/日本語?q=東京"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://user:pass@example.com/x'", url: Some("https://user:pass@example.com/x"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com:8443/x'", url: Some("https://example.com:8443/x"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/a?b=1&c=2", url: Some("https://example.com/a?b=1&c=2"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/a?b=1&c=2&d", url: Some("https://example.com/a?b=1&c=2"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl \"https://example.com/a?x=%20y&z=a%2Fb\"", url: Some("https://example.com/a?x=%20y&z=a%2Fb"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/a?empty=&noval&dup=1&dup=2'", url: Some("https://example.com/a?empty=&noval&dup=1&dup=2"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/a?redirect=https://other.com/b?c=d'", url: Some("https://example.com/a?redirect=https://other.com/b?c=d"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/a\\ b", url: Some("https://example.com/a%20b"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'X-Colon: a:b:c' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("X-Colon", "a:b:c")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'X-A: 1' -H 'X-A: 2' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("X-A", "2")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'x-a: 1' -H 'X-A: 2' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("x-a", "1"), ("X-A", "2")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Content-Type: application/json' -H 'content-type: text/plain' -d '{\"a\":1}' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "application/json"), ("content-type", "text/plain")], mode: "json", body: "{\"a\":1}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'X-Spaces:    lots   ' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("X-Spaces", "lots   ")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H \"Authorization: Bearer eyJhbGciOi.payload.sig\" https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("Authorization", "Bearer eyJhbGciOi.payload.sig")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Content-Type: application/xml' -d '<a><b>1</b></a>' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "application/xml")], mode: "xml", body: "<a><b>1</b></a>", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Content-Type: text/xml; charset=utf-8' -d '<a/>' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "text/xml; charset=utf-8")], mode: "xml", body: "<a/>", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Content-Type: application/soap+xml' -d '<e/>' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "application/soap+xml")], mode: "xml", body: "<e/>", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Content-Type: text/plain' -d 'hello world' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "text/plain")], mode: "text", body: "hello world", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Content-Type: application/x-ndjson' --data-binary $'{\"a\":1}\\n{\"b\":2}\\n' https://example.com/_bulk", url: Some("https://example.com/_bulk"), method: "POST", headers: &[("Content-Type", "application/x-ndjson")], mode: "text", body: "{\"a\":1}\n{\"b\":2}\n", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Content-Type: application/octet-stream' --data-binary @file.bin https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "application/octet-stream")], mode: "file", body: "", form: &[], multipart: &[], binary: &[("file.bin", "application/octet-stream")], auth: None },
    C { cmd: "curl --data-binary 'raw body' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[], mode: "formUrlEncoded", body: "", form: &[("raw body", "")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Content-Type: application/vnd.api+json' -d '{\"data\":{}}' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "application/vnd.api+json")], mode: "json", body: "{\"data\":{}}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Content-Type: application/graphql' -d 'query { a }' https://example.com/graphql", url: Some("https://example.com/graphql"), method: "POST", headers: &[("Content-Type", "application/graphql")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Content-Type: application/octet-stream' -d 'abc' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "application/octet-stream")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -d '{\"a\":1}' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[], mode: "formUrlEncoded", body: "", form: &[("{\"a\":1}", "")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -d 'justtext' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[], mode: "formUrlEncoded", body: "", form: &[("justtext", "")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -d 'a=1&b' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[], mode: "formUrlEncoded", body: "", form: &[("a", "1"), ("b", "")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -d 'a=%E3%81%82&b=%ZZ' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[], mode: "formUrlEncoded", body: "", form: &[("a", "あ"), ("b", "%ZZ")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Content-Type: application/x-www-form-urlencoded' --data-binary 'a=1&b=2' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "application/x-www-form-urlencoded")], mode: "formUrlEncoded", body: "", form: &[("a=1&b=2", "")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'X-Name: 山田太郎' -d '{\"名前\":\"太郎\"}' -H 'Content-Type: application/json' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("X-Name", "山田太郎"), ("Content-Type", "application/json")], mode: "json", body: "{\"名前\":\"太郎\"}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -d 'emoji=😀' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[], mode: "formUrlEncoded", body: "", form: &[("emoji", "😀")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/ | jq .", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/ && echo done", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/ ; echo next", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -s https://example.com/ > out.txt", url: Some("https://example.com/out.txt"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H \"X-Home: ${HOME}/x\" https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("X-Home", "/x")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'X-Lit: $USER' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("X-Lit", "$USER")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/ # trailing comment", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl \"https://example.com/\" -H \"X-Q: \\\"quoted\\\"\"", url: Some("https://example.com/"), method: "GET", headers: &[("X-Q", "\"quoted\"")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/' -H 'X-Esc: a\\b'", url: Some("https://example.com/"), method: "GET", headers: &[("X-Esc", "a\\b")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/ -H X-Bare:\\ value", url: Some("https://example.com/"), method: "GET", headers: &[("X-Bare", "value")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "CURL https://example.com/upper", url: Some("https://example.com/upper"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl\thttps://example.com/tab", url: Some("https://example.com/tab"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/crlf' \\\r\n  -H 'X: 1'", url: Some("https://example.com/crlf"), method: "GET", headers: &[("X", "1")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/unterminated", url: Some("https://example.com/unterminated"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'X: 1'", url: None, ..N },
    C { cmd: "curl", url: None, ..N },
    C { cmd: "curl -d a=b", url: None, ..N },
    C { cmd: "curl -L --max-time 10 --retry 3 https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --connect-timeout 5 https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -v -i --http1.1 https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --location --request POST 'https://api.example.com/v1/items' --header 'Content-Type: application/json' --data '{\"name\":\"x\"}'", url: Some("https://api.example.com/v1/items"), method: "POST", headers: &[("Content-Type", "application/json")], mode: "json", body: "{\"name\":\"x\"}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --location 'https://postman-echo.com/post' \\\n--header 'Content-Type: application/json' \\\n--data '{\n    \"key\": \"value\",\n    \"n\": 1\n}'", url: Some("https://postman-echo.com/post"), method: "POST", headers: &[("Content-Type", "application/json")], mode: "json", body: "{\"key\":\"value\",\"n\":1}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --location 'https://postman-echo.com/post' --form 'a=\"b\"' --form 'f=@\"/path/to/file.txt\"'", url: Some("https://postman-echo.com/post"), method: "POST", headers: &[("Content-Type", "multipart/form-data")], mode: "multipartForm", body: "", form: &[], multipart: &[("a", false, "b"), ("f", true, "/path/to/file.txt")], binary: &[], auth: None },
    C { cmd: "curl --request POST \\\n  --url 'https://example.com/api?x=1' \\\n  --header 'content-type: application/json' \\\n  --data '{\"a\": \"b\"}'", url: Some("https://example.com/api?x=1"), method: "POST", headers: &[("content-type", "application/json")], mode: "json", body: "{\"a\":\"b\"}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -X POST -H 'Content-Type: application/json' -d '{\"query\":\"{ me { id } }\",\"variables\":\"{\\\"a\\\":1}\"}' https://example.com/graphql", url: Some("https://example.com/graphql"), method: "POST", headers: &[("Content-Type", "application/json")], mode: "json", body: "{\"query\":\"{ me { id } }\",\"variables\":\"{\\\"a\\\":1}\"}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -X POST -H 'Content-Type: application/json' -d '{\"query\":\"{ me { id } }\",\"variables\":null}' https://example.com/graphql", url: Some("https://example.com/graphql"), method: "POST", headers: &[("Content-Type", "application/json")], mode: "json", body: "{\"query\":\"{ me { id } }\",\"variables\":null}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -X PUT -H 'Content-Type: application/json' -d '{\"query\":\"{ me }\"}' https://example.com/graphql", url: Some("https://example.com/graphql"), method: "PUT", headers: &[("Content-Type", "application/json")], mode: "json", body: "{\"query\":\"{ me }\"}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/graphql?query=%7Bme%7D'", url: Some("https://example.com/graphql?query=%7Bme%7D"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -X GET https://example.com/ -d a=1", url: Some("https://example.com/"), method: "GET", headers: &[], mode: "formUrlEncoded", body: "", form: &[("a", "1")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -I -X POST https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://a.example.com/ https://b.example.com/", url: Some("https://a.example.com/https://b.example.com/"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Host: x' 'https://example.com/a?x=1' -d 'p=1' -G", url: Some("https://example.com/a?x=1&p=1"), method: "GET", headers: &[("Host", "x")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H \"X: a*b\" https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("X", "a*b")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/?a=1 -H 'X: y'", url: Some("https://example.com/?a=1"), method: "GET", headers: &[("X", "y")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/*.json", url: Some("https://example.com/*.json"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H $'cookie: a=b\\'c' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("cookie", "a=b'c")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --data-raw $'{\"a\":\"\\\\u00e9\"}' -H 'Content-Type: application/json' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "application/json")], mode: "json", body: "{\"a\":\"é\"}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/' -H 'X: Don\\'t'", url: Some("https://example.com/"), method: "GET", headers: &[("X", "Don't")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -b 'a=1' -b 'b=2' -H 'cookie: c=3' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("Cookie", "a=1; b=2"), ("cookie", "c=3")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/' \\\n  -X 'POST' \\\n  -H 'accept: application/json' \\\n  -H 'Content-Type: multipart/form-data' \\\n  -F 'file=@image.png;type=image/png' \\\n  -F 'additionalMetadata=meta'", url: Some("https://example.com/"), method: "POST", headers: &[("accept", "application/json"), ("Content-Type", "multipart/form-data")], mode: "multipartForm", body: "", form: &[], multipart: &[("file", true, "image.png;type=image/png"), ("additionalMetadata", false, "meta")], binary: &[], auth: None },
    C { cmd: "curl -X 'GET' \\\n  'https://petstore.swagger.io/v2/pet/findByStatus?status=available' \\\n  -H 'accept: application/json'", url: Some("https://petstore.swagger.io/v2/pet/findByStatus?status=available"), method: "GET", headers: &[("accept", "application/json")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -sSL -X POST \"https://httpbin.org/anything?x=1&y=two words\" -H \"Content-Type: application/json\" -d \"{\\\"k\\\": \\\"v\\\"}\"", url: Some("https://httpbin.org/anything?x=1&y=two%20words"), method: "POST", headers: &[("Content-Type", "application/json")], mode: "json", body: "{\"k\":\"v\"}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl \"https://example.com/a?x=1\" --data-urlencode \"q=日本語 テスト\" -G", url: Some("https://example.com/a?x=1&q=日本語%20テスト"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -d 'a=1' -d '{\"b\":2}' -H 'Content-Type: application/json' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "application/json")], mode: "json", body: "a=1&{\"b\":2}", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -F 'a=1' -d 'b=2' https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "multipart/form-data")], mode: "multipartForm", body: "", form: &[], multipart: &[("a", false, "1")], binary: &[], auth: None },
    C { cmd: "curl -d @data.txt https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[], mode: "formUrlEncoded", body: "", form: &[("@data.txt", "")], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H 'Content-Type: application/json' --data-binary @body.json https://example.com/", url: Some("https://example.com/"), method: "POST", headers: &[("Content-Type", "application/json")], mode: "file", body: "", form: &[], multipart: &[], binary: &[("body.json", "application/json")], auth: None },
    C { cmd: "curl -H 'Accept:application/json' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[("Accept", "application/json")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -H ' X-Lead: 1' https://example.com/", url: Some("https://example.com/"), method: "GET", headers: &[(" X-Lead", "1")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --user-agent \"A B\" --header \"Content-Type: text/plain\" --data \"x\" --request PATCH https://example.com/", url: Some("https://example.com/"), method: "PATCH", headers: &[("User-Agent", "A B"), ("Content-Type", "text/plain")], mode: "text", body: "x", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "   curl   https://example.com/lead", url: Some("https://example.com/lead"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/ -H 'X: 1' \\", url: Some("https://example.com/"), method: "GET", headers: &[("X", "1")], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -X POST https://example.com/ -d 'a=1' -G", url: Some("https://example.com/?a=1"), method: "POST", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl -X POST https://example.com/x?y=1 -G -d 'a=1&b=2'", url: Some("https://example.com/x?y=1&a=1&b=2"), method: "POST", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/a?q=a+b&r=%2B'", url: Some("https://example.com/a?q=a+b&r=%2B"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl https://example.com/path/../x/./y", url: Some("https://example.com/path/../x/./y"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'HTTPS://Example.COM:443/X'", url: Some("https://example.com:443/X"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/a?' ", url: Some("https://example.com/a"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'https://example.com/a&b=1'", url: Some("https://example.com/a&b=1"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl 'http://[::1]:8080/x'", url: Some("http://[::1]:8080/x"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
    C { cmd: "curl --url example.com/x", url: Some("https://example.com/x"), method: "GET", headers: &[], mode: "none", body: "", form: &[], multipart: &[], binary: &[], auth: None },
];

fn same_json(a: &str, b: &str) -> bool {
    match (
        serde_json::from_str::<serde_json::Value>(a),
        serde_json::from_str::<serde_json::Value>(b),
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn check(case: &C) -> Result<(), String> {
    let got = Imported::from_command(case.cmd, false);
    let Some(url) = case.url else {
        return match got {
            None => Ok(()),
            Some(i) => Err(format!("JS: invalid; Rust: {}", i.url)),
        };
    };
    let Some(i) = got else {
        return Err("Rust found no request".into());
    };
    let mut errors = Vec::new();
    if i.url != url {
        errors.push(format!("url JS {url:?} Rust {:?}", i.url));
    }
    if i.method != case.method {
        errors.push(format!("method JS {} Rust {}", case.method, i.method));
    }
    let headers: Vec<(&str, &str)> = i
        .headers
        .iter()
        .map(|h| (h.name.as_str(), h.value.as_str()))
        .collect();
    if headers != case.headers {
        errors.push(format!("headers JS {:?} Rust {headers:?}", case.headers));
    }
    if i.body_type != case.mode {
        errors.push(format!("mode JS {} Rust {}", case.mode, i.body_type));
    }
    let body_ok = if case.mode == "json" {
        same_json(&i.body, case.body)
    } else {
        i.body == case.body
    };
    if !body_ok {
        errors.push(format!("body JS {:?} Rust {:?}", case.body, i.body));
    }
    let form: Vec<(&str, &str)> = i
        .form
        .iter()
        .map(|f| (f.name.as_str(), f.value.as_str()))
        .collect();
    if form != case.form {
        errors.push(format!("form JS {:?} Rust {form:?}", case.form));
    }
    let multipart: Vec<(&str, bool, String)> = i
        .multipart
        .iter()
        .map(|m| match &m.value {
            MultipartValue::Text(t) => (m.name.as_str(), false, t.clone()),
            MultipartValue::Files(f) => (m.name.as_str(), true, f.join("|")),
        })
        .collect();
    let want: Vec<(&str, bool, String)> = case
        .multipart
        .iter()
        .map(|(n, f, v)| (*n, *f, (*v).to_owned()))
        .collect();
    if multipart != want {
        errors.push(format!("multipart JS {want:?} Rust {multipart:?}"));
    }
    let binary: Vec<(&str, &str)> = i
        .binary
        .iter()
        .map(|b| (b.file_path.as_str(), b.content_type.as_str()))
        .collect();
    if binary != case.binary {
        errors.push(format!("binary JS {:?} Rust {binary:?}", case.binary));
    }
    let auth = i
        .parsed
        .auth
        .as_ref()
        .map(|a| (a.mode, a.username.as_str(), a.password.as_str()));
    if auth != case.auth {
        errors.push(format!("auth JS {:?} Rust {auth:?}", case.auth));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

fn run(cases: &[C]) {
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|c| check(c).err().map(|e| format!("{:?}\n    {e}", c.cmd)))
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} differ from Bruno:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn real_world_commands_match_bruno() {
    run(CORPUS);
}

/// `-d ''` (Chrome and Firefox write `--data-raw ''` for an empty body):
/// Bruno takes the empty data as no data, so the method stays GET and the
/// body mode none; the port makes it POST with an empty url-encoded form.
#[test]
fn empty_data_is_no_body() {
    run(&[
        C {
            cmd: "curl -d '' https://example.com/",
            url: Some("https://example.com/"),
            method: "GET",
            mode: "none",
            ..N
        },
        C {
            cmd: "curl -X POST 'https://example.com/' --data-raw ''",
            url: Some("https://example.com/"),
            method: "POST",
            mode: "none",
            ..N
        },
    ]);
}

/// A header value spanning lines: Bruno's `split(/:\s*(.+)/)` keeps the
/// first line; the port keeps the line break, which no HTTP header can
/// carry.
#[test]
fn header_value_stops_at_line_break() {
    run(&[C {
        cmd: "curl https://example.com/ -H 'X-Multi: line1\nline2'",
        url: Some("https://example.com/"),
        method: "GET",
        headers: &[("X-Multi", "line1")],
        mode: "none",
        ..N
    }]);
}

/// A single-quoted value that ends in a backslash: shell-quote ends the
/// word at `\''` and goes on with the next flag; the port reads the `\'`
/// as Bruno's escaped quote and swallows `-H 'Y: b'` into the first value.
#[test]
fn backslash_before_closing_quote() {
    run(&[C {
        cmd: "curl 'https://example.com/' -H 'X: a\\'' -H 'Y: b'",
        url: Some("https://example.com/"),
        method: "GET",
        headers: &[("X", "a\\"), ("Y", "b")],
        mode: "none",
        ..N
    }]);
}

/// `-H "Cookie: …"` before `-b`: Bruno's Cookie header is the `-b` text
/// alone (the -H value is replaced); the port joins both.
#[test]
fn cookie_flag_replaces_cookie_header() {
    run(&[C {
        cmd: "curl https://example.com/ -H \"Cookie: a=1\" -b \"b=2\"",
        url: Some("https://example.com/"),
        method: "GET",
        headers: &[("Cookie", "b=2")],
        mode: "none",
        ..N
    }]);
}

/// shell-quote starts a comment at an unquoted `#` even inside a word, so
/// Bruno drops the fragment and every flag after it.
#[test]
fn unquoted_hash_starts_a_comment() {
    run(&[C {
        cmd: "curl https://example.com/a#frag -H 'X: 1'",
        url: Some("https://example.com/a"),
        method: "GET",
        mode: "none",
        ..N
    }]);
}

/// `$'..'` inside double quotes, `\'` inside double quotes and `${`:
/// small tokenizer differences from Bruno's pre-pass and shell-quote.
#[test]
fn tokenizer_edge_cases() {
    run(&[
        C {
            cmd: "curl -H \"X: $'a'\" https://example.com/",
            url: Some("https://example.com/"),
            method: "GET",
            headers: &[("X", "'a'")],
            mode: "none",
            ..N
        },
        C {
            cmd: "curl -H \"X: it\\'s\" https://example.com/",
            url: Some("https://example.com/"),
            method: "GET",
            headers: &[("X", "it'\\''s")],
            mode: "none",
            ..N
        },
        C {
            cmd: "curl -H \"X: ${\" https://example.com/",
            ..N
        },
    ]);
}

/// Hosts with non-ASCII labels: Node's url.parse writes them in punycode.
#[test]
fn idn_host_in_punycode() {
    run(&[C {
        cmd: "curl 'https://例え.jp/パス?キー=値'",
        url: Some("https://xn--r8jz45g.jp/パス?キー=値"),
        method: "GET",
        mode: "none",
        ..N
    }]);
}

/// New Request › From cURL writes `settings: { encodeUrl: false,
/// forwardAuthorizationHeader: false }` (Sidebar/NewRequest); the port
/// keeps the default (true).
#[test]
fn from_curl_does_not_forward_authorization() {
    let req = super::request_from_curl("curl -u a:b https://example.com/", false).unwrap();
    assert!(!req.settings.encode_url);
    assert!(!req.settings.forward_authorization);
}

/// No input, however broken, may panic; most give a request or `None`.
#[test]
fn malformed_commands_never_panic() {
    let pieces = [
        "curl",
        " ",
        "'",
        "\"",
        "$'",
        "\\",
        "\\\n",
        "\r\n",
        "${",
        "}",
        "$",
        "#",
        "&",
        "|",
        ";",
        "(",
        ")",
        "<",
        ">",
        "-H",
        "-d",
        "-F",
        "-u",
        "-X",
        "--url",
        "-G",
        "-b",
        "--json",
        "=",
        "@",
        ":",
        "https://e.com/",
        "{{",
        "}}",
        "é",
        "日本",
        "😀",
        "\u{0}",
        "\\x",
        "\\u12",
        "?",
        "*",
        "%",
        "%zz",
        "a=b",
        ";type=",
        "\t",
    ];
    // A fixed pseudo-random walk over the pieces.
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    for _ in 0..4000 {
        let mut cmd = String::from("curl ");
        for _ in 0..(seed % 12) + 1 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            cmd.push_str(pieces[(seed % pieces.len() as u64) as usize]);
        }
        let result = std::panic::catch_unwind(|| {
            let _ = Imported::from_command(&cmd, false);
            let _ = Imported::from_command(&cmd, true);
            let _ = super::detect_graphql(&cmd);
            let mut req = bruno_files::Request::default();
            let _ = super::apply_paste(&mut req, &cmd);
        });
        assert!(result.is_ok(), "panicked on {cmd:?}");
    }
}

#[test]
fn mismatched_quotes_give_a_request_not_a_panic() {
    for cmd in [
        "curl 'https://example.com/unterminated",
        "curl \"https://example.com/unterminated -H 'X: 1'",
        "curl https://example.com/ -H 'X: 1",
        "curl https://example.com/ -d \"{\\\"a\\\": 1",
        "curl $'https://example.com/\\",
        "curl https://example.com/ \\",
    ] {
        let got = Imported::from_command(cmd, false);
        assert!(
            got.is_some_and(|i| i.url.starts_with("https://example.com/")),
            "{cmd}"
        );
    }
    // Nothing that could be a URL: Bruno's Invalid cURL command.
    for cmd in ["curl", "curl -H 'X: 1'", "curl -d a=b", "curl '", "   "] {
        assert!(Imported::from_command(cmd, false).is_none(), "{cmd}");
    }
}

/// Bruno's `/^\s*curl\s/i` paste test.
#[test]
fn paste_detection() {
    for yes in [
        "curl x",
        "  CURL\thttps://e.com",
        "\ncurl\n'x'",
        "Curl -I x",
        "\u{3000}curl x",
    ] {
        assert!(super::is_curl(yes), "{yes:?}");
    }
    for no in [
        "curl",
        "curlx",
        "xcurl x",
        "curl.exe x",
        "https://e.com curl x",
        "",
        "cur l",
    ] {
        assert!(!super::is_curl(no), "{no:?}");
    }
}

/// A pasted command replaces the URL, method, headers (only when it has
/// some), body and auth, as Bruno's handleHttpPaste does; what the command
/// does not set stays.
#[test]
fn paste_keeps_what_the_command_does_not_set() {
    let mut req = bruno_files::Request {
        url: "https://old.example.com".into(),
        method: "PUT".into(),
        headers: vec![bruno_files::Field {
            name: "X-Old".into(),
            value: "1".into(),
            ..Default::default()
        }],
        auth_type: "bearer".into(),
        body_type: "json".into(),
        body: "{\"old\":true}".into(),
        ..Default::default()
    };
    super::apply_paste(&mut req, "curl https://new.example.com/a?x=1").unwrap();
    assert_eq!(req.url, "https://new.example.com/a?x=1");
    assert_eq!(req.method, "GET");
    assert_eq!(req.headers.len(), 1, "no -H: old headers stay");
    assert_eq!(req.auth_type, "bearer", "no -u: auth stays");
    assert_eq!(req.body_type, "none");
    assert_eq!(req.params.len(), 1);
    assert_eq!(req.params[0].name, "x");
    // An invalid command changes nothing.
    let before = req.clone();
    assert!(super::apply_paste(&mut req, "curl -H 'X: 1'").is_none());
    assert_eq!(req, before);
    // Headers and digest auth from the command.
    super::apply_paste(
        &mut req,
        "curl --digest -u u:p -H 'A: 1' -H 'Content-Type: text/plain' -d hi https://e.com/",
    )
    .unwrap();
    assert_eq!(req.headers.len(), 2);
    assert_eq!(req.auth_type, "digest");
    assert_eq!((req.body_type.as_str(), req.body.as_str()), ("text", "hi"));
}

/// A GraphQL request's paste fills URL, method, headers, query and
/// variables, never the HTTP body or auth.
#[test]
fn graphql_paste() {
    let mut req = bruno_files::Request {
        body_type: "graphql".into(),
        auth_type: "inherit".into(),
        ..Default::default()
    };
    super::apply_paste(
        &mut req,
        r#"curl -u a:b -X POST -H 'Content-Type: application/json' -d '{"query":"{ me { id } }","variables":"{\"a\":1}"}' https://example.com/graphql"#,
    )
    .unwrap();
    assert_eq!(req.url, "https://example.com/graphql");
    assert_eq!(req.method, "POST");
    assert_eq!(req.graphql.query, "{ me { id } }");
    assert_eq!(req.graphql.variables, "{\n  \"a\": 1\n}");
    assert_eq!(req.body_type, "graphql");
    assert_eq!(req.auth_type, "inherit");
}

/// The file New Request › From cURL writes reads back with every part of
/// the imported request, in both formats.
#[test]
fn created_request_files_keep_the_import() {
    let commands = [
        (
            "curl -X PATCH 'https://e.com/u/{{id}}?a=1&b' -H 'X-A: ü' -H 'Content-Type: application/json' --data-raw $'{\"n\":\"it\\'s\"}' --digest -u 'a:b:c'",
            false,
        ),
        (
            "curl -F 'name=日本' -F 'avatar=@/tmp/me.png' https://e.com/up --ntlm -u 'DOM\\\\u:p'",
            false,
        ),
        ("curl -d 'a=1&a=2&b=x%20y' https://e.com/f", false),
        (
            "curl -H 'Content-Type: application/octet-stream' --data-binary @payload.bin https://e.com/bin",
            false,
        ),
        (
            r#"curl -H 'Content-Type: application/json' -d '{"query":"query Q($id: ID!) { node(id: $id) { id } }","variables":{"id":"1"}}' https://e.com/graphql"#,
            true,
        ),
    ];
    for (bru, marker) in [(true, "bruno.json"), (false, "opencollection.yml")] {
        let tmp = tempfile::tempdir().unwrap();
        let contents = if bru {
            "{\n  \"version\": \"1\",\n  \"name\": \"API\",\n  \"type\": \"collection\"\n}\n"
        } else {
            "opencollection: 1.0.0\ninfo:\n  name: API\n"
        };
        std::fs::write(tmp.path().join(marker), contents).unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for (n, (cmd, graphql)) in commands.iter().enumerate() {
            let mut req = super::request_from_curl(cmd, *graphql).unwrap();
            req.name = format!("Imported {n}");
            let path =
                crate::fsops::create_request_from(&root, &root, &req.name.clone(), req.clone())
                    .unwrap();
            let back = Document::open(&path).unwrap().request;
            let what = format!("{cmd} ({marker})");
            assert_eq!(back.url, req.url, "{what}");
            assert_eq!(back.method, req.method, "{what}");
            assert_eq!(back.headers, req.headers, "{what}");
            assert_eq!(back.params, req.params, "{what}");
            assert_eq!(back.body_type, req.body_type, "{what}");
            assert_eq!(back.body, req.body, "{what}");
            assert_eq!(back.form, req.form, "{what}");
            assert_eq!(back.multipart, req.multipart, "{what}");
            assert_eq!(back.binary, req.binary, "{what}");
            assert_eq!(back.auth_type, req.auth_type, "{what}");
            assert_eq!(back.auth, req.auth, "{what}");
            assert_eq!(back.graphql, req.graphql, "{what}");
        }
    }
}
