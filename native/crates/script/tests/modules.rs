use bruno_script::{run, State};

fn check(source: &str) {
    let report = run(&mut State::default(), source).unwrap();
    assert_eq!(report.failed(), 0, "{report:?}");
}

#[test]
fn compression_roundtrips_binary_views_and_bounds_expansion() {
    check(
        r#"
        const z = require("node:zlib");
        expect(z).to.equal(require("zlib"));
        const input = Buffer.from([11,0,255,7,9]).subarray(1,4);
        for (const [encode, decode] of [
          ["gzipSync","gunzipSync"], ["deflateSync","inflateSync"],
          ["deflateRawSync","inflateRawSync"], ["brotliCompressSync","brotliDecompressSync"]
        ]) {
          const compressed = z[encode](input);
          expect(z[decode](compressed).toString("hex")).to.equal("00ff07");
          expect(() => z[decode](compressed, {maxOutputLength: 2})).to.throw();
        }
        const gzip = z.gzipSync("世界");
        expect(z.gunzipSync(Buffer.concat([gzip,gzip])).toString()).to.equal("世界世界");
        expect(() => z.gunzipSync(gzip.slice(0,-2))).to.throw();
        expect(() => z.gzipSync("", {level: 10})).to.throw();
        const chunk = z.gzipSync(Buffer.alloc(1024 * 1024 + 1));
        expect(() => z.gunzipSync(Buffer.concat([chunk,chunk]))).to.throw();
    "#,
    );
}

#[test]
fn pre_request_signs_unicode_and_binary_with_known_digests() {
    let mut state = State {
        body: "hello, 世界".into(),
        ..Default::default()
    };
    run(&mut state, r#"
        const C = require("crypto-js");
        const data = C.enc.Utf8.parse(req.getBody({raw:true}));
        const key = C.enc.Hex.parse("66697874757265");
        const signature = C.HmacSHA256(data, key);
        req.setHeader("X-Signature", signature.toString(C.enc.Base64));
        const node = require("node:crypto");
        const result = node.createHmac("sha-256", Buffer.from("fixture"))
          .update("hello, ").update(Buffer.from("世界")).digest("base64");
        expect(result).to.equal(req.getHeader("x-signature"));
        expect(C.enc.Utf8.stringify(data)).to.equal(req.body);
        expect(C.lib.WordArray.create(key.words, key.sigBytes).toString(C.enc.Utf8)).to.eq("fixture");
        expect(require("crypto-js/sha256")("abc").toString())
          .to.equal("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        expect(C.MD5("").toString()).to.eq("d41d8cd98f00b204e9800998ecf8427e");
        expect(C.SHA1("abc").toString()).to.eq("a9993e364706816aba3e25717850c26c9cd0d89d");
        expect(C.SHA512("abc").sigBytes).to.equal(64);
        expect(node.getHashes()).to.include("sha256");
        const slice = Buffer.from([0,97,98,99,0]).subarray(1,4);
        const hash = node.createHash("sha256").update(slice);
        slice.fill(0);
        expect(hash.digest("hex")).to.equal(C.SHA256("abc").toString());
        expect(() => hash.digest()).to.throw();
        expect(node.timingSafeEqual(Buffer.from("ok"), Buffer.from("ok"))).to.be.true;
        expect(node.timingSafeEqual(Buffer.from("ok"), Buffer.from("no"))).to.be.false;
    "#).unwrap();
    assert_eq!(
        state.headers[0].1,
        "DEBeO0Mc1ftTlfuRF8VT4K39byqY4EwuUkQgc1ia/lc="
    );
}

#[test]
fn cryptojs_passphrase_format_interoperates_with_openssl() {
    check(
        r#"
        const { AES, enc } = require("crypto-js");
        const ciphertext = AES.encrypt("example", "fixture");
        expect(AES.decrypt(ciphertext, "fixture").toString(enc.Utf8)).to.equal("example");
        // AES-256-CBC with MD5 EVP_BytesToKey and salt 0001020304050607.
        const known = "U2FsdGVkX18AAQIDBAUGB4LluFUjeSfE/8Mdyj0w22s=";
        expect(AES.decrypt(known, "fixture").toString(enc.Utf8)).to.equal("hello, 世界");
        expect(() => AES.encrypt("test", "fixture", {mode: "unknown"})).to.throw();
    "#,
    );
}

#[test]
fn uuid_and_nanoid_survive_phase_changes() {
    let mut state = State::default();
    run(
        &mut state,
        r#"
        const {v4} = require("uuid");
        const {nanoid} = require("nanoid");
        bru.setVar("id", v4());
        bru.setVar("short", nanoid());
        const bytes = new Uint8Array(8);
        const target = bytes.subarray(2,6);
        expect(crypto.getRandomValues(target)).to.equal(target);
        expect(require("node:util").types.isUint8Array(target)).to.be.true;
        expect(bytes[1]).to.eq(0);
        expect(bytes[6]).to.eq(0);
        expect(Buffer.isBuffer(crypto.randomBytes(6))).to.be.true;
    "#,
    )
    .unwrap();
    let report = run(&mut state, r#"
        test("identifiers", () => {
            expect(bru.getVar("id")).to.match(/^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/);
            expect(require("uuid").validate(crypto.randomUUID())).to.be.true;
            expect(bru.getVar("short")).to.match(/^[\w-]{21}$/);
        });
    "#).unwrap();
    assert_eq!(report.passed(), 1, "{report:?}");
}

#[test]
fn binary_encodings_handle_views_and_non_ascii() {
    check(
        r#"
        expect(require("buffer").Buffer).to.equal(Buffer);
        const binary = "\x00\xff\xfe";
        expect(require("btoa")(binary)).to.eq("AP/+");
        expect(require("atob")("AP/+")).to.eq(binary);
        expect(() => btoa("東京")).to.throw();
        const bytes = Buffer.from("AP_-", "base64url");
        expect(bytes.toString("hex")).to.eq("00fffe");
        expect(bytes.toString("base64url")).to.eq("AP_-");
        expect(Buffer.concat([Buffer.from("ab"), Buffer.alloc(3, 99)]).toString()).to.eq("abccc");
        expect(Buffer.from("6869", "hex").toString()).to.eq("hi");
        expect(Buffer.from("🚲").length).to.eq(4);
        expect(Buffer.from("").toString()).to.eq("");
        const encoded = new TextEncoder().encode("日本語");
        expect(encoded).to.be.instanceOf(Uint8Array);
        expect(Buffer.isBuffer(encoded)).to.be.false;
        expect(new TextDecoder().decode(encoded.subarray(3))).to.eq("本語");
        expect(new TextDecoder("utf-16le").decode(new Uint8Array([97,0,98,0]))).to.eq("ab");
    "#,
    );
}

#[test]
fn url_edits_and_duplicate_query_keys_stay_synchronized() {
    check(
        r#"
        const url = new URL("../api?q=hello+world&q=2#x", "https://EXAMPLE.org/root/path");
        const params = url.searchParams;
        expect(params.getAll("q")).to.eql(["hello world", "2"]);
        params.set("q", "a + b");
        params.append("ok", "!");
        url.pathname = "/new path";
        expect(url.href).to.equal("https://example.org/new%20path?q=a+%2B+b&ok=%21#x");
        url.search = "?z=2&b=1";
        expect(url.searchParams).to.equal(params);
        params.sort();
        expect(url.search).to.eq("?b=1&z=2");
        params.delete("b");
        expect(Array.from(params)).to.eql([["z", "2"]]);
        expect(new URLSearchParams({q:"你好"}).toString()).to.eq("q=%E4%BD%A0%E5%A5%BD");
        const qs = require("node:querystring");
        const parsed = qs.parse("name:a+b;name:b;__proto__:value", ";", ":");
        expect(parsed.name).to.eql(["a b","b"]);
        expect(parsed.__proto__).to.eq("value");
        expect(qs.stringify({name:parsed.name})).to.eq("name=a%20b&name=b");
        expect(() => new URL("relative")).to.throw();
    "#,
    );
}

#[test]
fn lodash_json_helpers_and_header_lists() {
    check(
        r#"
        res.setBody({items: [{id:1}, {id:2}, {id:2}]});
        const {uniq, map, find, groupBy, set} = require("lodash");
        expect(uniq(map(res.body.items,"id"))).to.eql([1,2]);
        const list = [];
        _.each(res.body.items, (item, i) => list.push([i, item.id]));
        expect(list[2]).to.eql([2,2]);
        expect(find(res.body.items,{id:2})).to.eql({id:2});
        expect(groupBy(res.body.items, "id")[2]).to.have.lengthOf(2);
        expect(require("lodash/get")(res.body,"items[1].id")).to.eq(2);
        expect(_.get(res.body, "missing", 42)).to.eq(42);
        expect(set({}, "data[0].id", 3)).to.eql({data:[{id:3}]});
        set({}, "__proto__.polluted", true);
        expect({}.polluted).to.be.undefined;
        req.headerList.populate([{key:"A", value:"1"}, {key:"a", value:"2"}]);
        req.headerList.add("A", "2");
        expect(req.headerList.one("a")).to.eql({key:"A",value:"1"});
        expect(req.headerList.has("a","2")).to.be.true;
        expect(req.headerList.indexOf({key:"a",value:"2"})).to.eq(1);
        req.headerList.remove(h => h.value === "2");
        expect(req.headerList.map(h => h.value)).to.eql(["1"]);
        expect(res.headerList.clear).to.be.undefined;
    "#,
    );
}

#[test]
fn metadata_and_variable_scopes_obey_precedence_and_commit_atomically() {
    let mut state = State::default();
    state.scopes.env_name = Some("test".into());
    state.scopes.collection_name = Some("collection".into());
    state.scopes.folder.insert("id".into(), "folder".into());
    state.scopes.request.insert("id".into(), "request".into());
    state.scopes.global_env.insert("old".into(), "1".into());
    let report = run(
        &mut state,
        r#"
        expect(bru.getEnvName()).to.eq("test");
        expect(bru.getCollectionName()).to.eq("collection");
        expect(bru.getFolderVar("id")).to.eq("folder");
        expect(bru.getRequestVar("id")).to.eq("request");
        bru.deleteAllGlobalEnvVars();
        bru.setGlobalEnvVar("base","global");
        bru.setCollectionVar("base","collection");
        bru.setCollectionVar("url","{{base}}/{{id}}");
        expect(bru.getCollectionVar("url")).to.eq("collection/request");
        bru.setEnvVar("base","env");
        bru.setVar("id","runtime");
        expect(bru.getCollectionVar("url")).to.eq("env/runtime");
        expect(bru.getAllCollectionVars().url).to.eq("{{base}}/{{id}}");
    "#,
    )
    .unwrap();
    assert_eq!(report.changed_collection, ["base", "url"]);
    assert_eq!(report.changed_global_env, ["old", "base"]);
    let before = state.clone();
    run(
        &mut state,
        r#"
        expect(bru.getGlobalEnvVar("base")).to.eq("global");
        expect(bru.hasCollectionVar("url")).to.be.true;
    "#,
    )
    .unwrap();
    assert!(run(
        &mut state,
        "bru.deleteAllCollectionVars(); bru.deleteAllGlobalEnvVars(); throw 'error';"
    )
    .is_err());
    assert_eq!(state, before);
}

#[test]
fn modules_are_closed_bounded_and_per_run() {
    let mut state = State::default();
    run(&mut state, "require('uuid').marker = true").unwrap();
    run(
        &mut state,
        r#"
        expect(require("uuid").marker).to.be.undefined;
        expect(require("node:crypto")).to.equal(require("crypto"));
        expect(require("node:path").join("abc", "..", "xyz")).to.equal("xyz");
        for (const name of ["fs","node:fs","node:os","net","http","axios","child_process",
                            "vm","std","__proto__","constructor","./local.js","/tmp/example"]) {
            expect(() => require(name)).to.throw("Cannot find module");
        }
        expect(globalThis.host).to.be.undefined;
        expect(() => crypto.randomBytes(65537)).to.throw();
        expect(() => crypto.createHash("unsupported")).to.throw();
        expect(() => Buffer.alloc(2097153).toString("base64")).to.throw();
        expect(() => new URL("https://example.org/" + "x".repeat(65536))).to.throw();
    "#,
    )
    .unwrap();
    assert!(run(&mut state, "bru.setVar('x',1); require('fs')").is_err());
    assert!(state.vars.is_empty());
}

#[test]
fn typed_scope_variables_read_back_as_typed_values() {
    let mut state = State::default();
    for (scope, name, value) in [
        ("request", "count", "42"),
        ("request", "flag", "true"),
        ("folder", "config", "{\"a\":[1,2]}"),
    ] {
        let map = if scope == "request" {
            &mut state.scopes.request
        } else {
            &mut state.scopes.folder
        };
        map.insert(name.into(), value.into());
        state.scopes.typed.insert((scope.into(), name.into()));
    }
    state.scopes.request.insert("text".into(), "42".into());
    run(
        &mut state,
        r#"
        expect(bru.getRequestVar("count")).to.equal(42);
        expect(bru.getRequestVar("flag")).to.equal(true);
        expect(bru.getRequestVar("text")).to.equal("42");
        expect(bru.getFolderVar("config")).to.eql({a: [1, 2]});
        expect(bru.interpolate("{{count}}-{{config}}")).to.equal('42-{"a":[1,2]}');
    "#,
    )
    .unwrap();
}
