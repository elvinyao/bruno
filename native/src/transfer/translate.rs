//! Postman → Bruno script translation by Bruno's find-and-replace table
//! (`postman-translations.js`), and its reverse for Export to Postman.
//! Bruno's desktop app first tries an AST translator and uses this table
//! when that fails; the native app always uses the table.
use regex::Regex;
use std::sync::OnceLock;

const TABLE: &[(&str, &str)] = &[
    (r"pm\.environment\.get\(", "bru.getEnvVar("),
    (r"pm\.environment\.set\(", "bru.setEnvVar("),
    (r"pm\.variables\.get\(", "bru.getVar("),
    (r"pm\.variables\.set\(", "bru.setVar("),
    (r"pm\.variables\.replaceIn\(", "bru.interpolate("),
    (r"pm\.collectionVariables\.get\(", "bru.getCollectionVar("),
    (r"pm\.collectionVariables\.set\(", "bru.setCollectionVar("),
    (r"pm\.collectionVariables\.has\(", "bru.hasCollectionVar("),
    (
        r"pm\.collectionVariables\.unset\(",
        "bru.deleteCollectionVar(",
    ),
    (
        r"pm\.collectionVariables\.clear\(",
        "bru.deleteAllCollectionVars(",
    ),
    (
        r"pm\.collectionVariables\.toObject\(",
        "bru.getAllCollectionVars(",
    ),
    (r"pm\.setNextRequest\(null\)", "bru.runner.stopExecution()"),
    (r"pm\.setNextRequest\(", "bru.runner.setNextRequest("),
    (r"pm\.test\(", "test("),
    (
        r"pm.response.to.have\.status\(",
        "expect(res.getStatus()).to.equal(",
    ),
    (
        r"pm\.response\.to\.have\.status\(",
        "expect(res.getStatus()).to.equal(",
    ),
    (r"pm\.response\.json\(", "res.getBody("),
    (r"pm\.expect\(", "expect("),
    (
        r"pm\.environment\.has\(([^)]+)\)",
        "bru.getEnvVar($1) !== undefined && bru.getEnvVar($1) !== null",
    ),
    (r"pm\.response\.code", "res.getStatus()"),
    (r"pm\.response\.text\(\)", "JSON.stringify(res.getBody())"),
    (r"pm\.expect\.fail\(", "expect.fail("),
    (r"pm\.response\.responseTime", "res.getResponseTime()"),
    (r"pm\.globals\.set\(", "bru.setGlobalEnvVar("),
    (r"pm\.globals\.get\(", "bru.getGlobalEnvVar("),
    (r"pm\.globals\.has\(", "bru.hasGlobalEnvVar("),
    (r"pm\.globals\.unset\(", "bru.deleteGlobalEnvVar("),
    (r"pm\.globals\.toObject\(", "bru.getAllGlobalEnvVars("),
    (r"pm\.globals\.clear\(", "bru.deleteAllGlobalEnvVars("),
    (r"pm\.environment\.toObject\(", "bru.getAllEnvVars("),
    (r"pm\.environment\.clear\(", "bru.deleteAllEnvVars("),
    (r"pm\.variables\.toObject\(", "bru.getAllVars("),
    (r"pm\.request\.headers\.remove\(", "req.deleteHeader("),
    (r"pm\.request\.headers\.get\(", "req.headerList.get("),
    (r"pm\.request\.headers\.has\(", "req.headerList.has("),
    (r"pm\.request\.headers\.one\(", "req.headerList.one("),
    (r"pm\.request\.headers\.all\(", "req.headerList.all("),
    (r"pm\.request\.headers\.idx\(", "req.headerList.idx("),
    (r"pm\.request\.headers\.count\(", "req.headerList.count("),
    (
        r"pm\.request\.headers\.indexOf\(",
        "req.headerList.indexOf(",
    ),
    (r"pm\.request\.headers\.find\(", "req.headerList.find("),
    (r"pm\.request\.headers\.filter\(", "req.headerList.filter("),
    (r"pm\.request\.headers\.each\(", "req.headerList.each("),
    (r"pm\.request\.headers\.map\(", "req.headerList.map("),
    (r"pm\.request\.headers\.reduce\(", "req.headerList.reduce("),
    (
        r"pm\.request\.headers\.toObject\(",
        "req.headerList.toObject(",
    ),
    (r"pm\.request\.headers\.clear\(", "req.headerList.clear("),
    (r"pm\.request\.headers\.add\(", "req.headerList.add("),
    (r"pm\.request\.headers\.upsert\(", "req.headerList.upsert("),
    (
        r"pm\.request\.headers\.toString\(",
        "req.headerList.toString(",
    ),
    (r"pm\.request\.headers\.toJSON\(", "req.headerList.toJSON("),
    (
        r"pm\.request\.headers\.populate\(",
        "req.headerList.populate(",
    ),
    (
        r"pm\.request\.headers\.repopulate\(",
        "req.headerList.repopulate(",
    ),
    (
        r"pm\.request\.headers\.assimilate\(",
        "req.headerList.assimilate(",
    ),
    (r"pm\.request\.headers\.prepend\(", "req.headerList.add("),
    (r"pm\.request\.headers\.insert\(", "req.headerList.add("),
    (
        r"pm\.request\.headers\.insertAfter\(",
        "req.headerList.add(",
    ),
    (r"pm\.response\.headers\.get\(", "res.getHeader("),
    (r"pm\.response\.headers\.has\(", "res.headerList.has("),
    (r"pm\.response\.headers\.one\(", "res.headerList.one("),
    (r"pm\.response\.headers\.all\(", "res.headerList.all("),
    (r"pm\.response\.headers\.idx\(", "res.headerList.idx("),
    (r"pm\.response\.headers\.count\(", "res.headerList.count("),
    (
        r"pm\.response\.headers\.indexOf\(",
        "res.headerList.indexOf(",
    ),
    (r"pm\.response\.headers\.find\(", "res.headerList.find("),
    (r"pm\.response\.headers\.filter\(", "res.headerList.filter("),
    (r"pm\.response\.headers\.each\(", "res.headerList.each("),
    (r"pm\.response\.headers\.map\(", "res.headerList.map("),
    (r"pm\.response\.headers\.reduce\(", "res.headerList.reduce("),
    (
        r"pm\.response\.headers\.toObject\(",
        "res.headerList.toObject(",
    ),
    (
        r"pm\.response\.headers\.toString\(",
        "res.headerList.toString(",
    ),
    (r"pm\.response\.headers\.toJSON\(", "res.headerList.toJSON("),
    (
        r"pm\.response\.to\.have\.jsonSchema\(",
        "expect(res.getBody()).to.have.jsonSchema(",
    ),
    (
        r"pm\.response\.to\.not\.have\.jsonSchema\(",
        "expect(res.getBody()).to.not.have.jsonSchema(",
    ),
    (
        r"pm\.response\.not\.to\.have\.jsonSchema\(",
        "expect(res.getBody()).not.to.have.jsonSchema(",
    ),
    (
        r"pm\.response\.to\.have\.not\.jsonSchema\(",
        "expect(res.getBody()).to.have.not.jsonSchema(",
    ),
    (
        r"pm\.response\.to\.have\.jsonBody\(",
        "expect(res.getBody()).to.have.jsonBody(",
    ),
    (
        r"pm\.response\.to\.not\.have\.jsonBody\(",
        "expect(res.getBody()).to.not.have.jsonBody(",
    ),
    (
        r"pm\.response\.not\.to\.have\.jsonBody\(",
        "expect(res.getBody()).not.to.have.jsonBody(",
    ),
    (
        r"pm\.response\.to\.have\.not\.jsonBody\(",
        "expect(res.getBody()).to.have.not.jsonBody(",
    ),
    (
        r"pm\.response\.to\.have\.body\(",
        "expect(res.getBody()).to.equal(",
    ),
    (
        r"pm\.response\.to\.have\.header\(",
        "expect(res.getHeaders()).to.have.property(",
    ),
    (r"pm\.response\.size\(\)", "res.getSize()"),
    (r"pm\.response\.size\(\)\.body", "res.getSize().body"),
    (r"pm\.response\.responseSize", "res.getSize().body"),
    (r"pm\.response\.size\(\)\.header", "res.getSize().header"),
    (r"pm\.response\.size\(\)\.total", "res.getSize().total"),
    (r"pm\.environment\.name", "bru.getEnvName()"),
    (r"pm\.response\.status", "res.statusText"),
    (r"pm\.response\.headers", "res.getHeaders()"),
    (
        r"tests\['([^']+)'\]\s*=\s*([^;]+);",
        "test(\"${1}\", function() { expect(Boolean(${2})).to.be.true; });",
    ),
    (r"pm\.request\.url\.getHost\(\)", "req.getHost()"),
    (r"pm\.request\.url\.getPath\(\)", "req.getPath()"),
    (
        r"pm\.request\.url\.getQueryString\(\)",
        "req.getQueryString()",
    ),
    (r"pm\.request\.url\.variables", "req.getPathParams()"),
    (r"pm\.request\.url", "req.getUrl()"),
    (r"pm\.request\.method", "req.getMethod()"),
    (r"pm\.request\.headers", "req.getHeaders()"),
    (r"pm\.request\.body", "req.getBody()"),
    (r"pm\.info\.requestName", "req.getName()"),
    (r"request\.url", "req.getUrl()"),
    (r"request\.method", "req.getMethod()"),
    (r"request\.headers", "req.getHeaders()"),
    (r"request\.body", "req.getBody()"),
    (r"request\.name", "req.getName()"),
    (r"postman\.setEnvironmentVariable\(", "bru.setEnvVar("),
    (r"postman\.getEnvironmentVariable\(", "bru.getEnvVar("),
    (r"postman\.clearEnvironmentVariable\(", "bru.deleteEnvVar("),
    (
        r"pm\.execution\.skipRequest\(\)",
        "bru.runner.skipRequest()",
    ),
    (r"pm\.execution\.skipRequest", "bru.runner.skipRequest"),
    (
        r"pm\.execution\.setNextRequest\(null\)",
        "bru.runner.stopExecution()",
    ),
    (
        r"pm\.execution\.setNextRequest\(",
        "bru.runner.setNextRequest(",
    ),
    (
        r"pm\.cookies\.jar\(\)\.get\(",
        "bru.cookies.jar().getCookie(",
    ),
    (
        r"pm\.cookies\.jar\(\)\.set\(",
        "bru.cookies.jar().setCookie(",
    ),
    (
        r"pm\.cookies\.jar\(\)\.unset\(",
        "bru.cookies.jar().deleteCookie(",
    ),
    (
        r"pm\.cookies\.jar\(\)\.clear\(",
        "bru.cookies.jar().deleteCookies(",
    ),
    (
        r"pm\.cookies\.jar\(\)\.getAll\(",
        "bru.cookies.jar().getCookies(",
    ),
    (r"pm\.cookies\.jar\(\)", "bru.cookies.jar()"),
    (r"pm\.cookies\.get\(", "bru.cookies.get("),
    (r"pm\.cookies\.has\(", "bru.cookies.has("),
    (r"pm\.cookies\.toObject\(", "bru.cookies.toObject("),
    (r"pm\.cookies\.toString\(", "bru.cookies.toString("),
    (r"pm\.cookies\.clear\(", "bru.cookies.clear("),
    (r"pm\.cookies\.remove\(", "bru.cookies.delete("),
    (r"pm\.cookies\.one\(", "bru.cookies.one("),
    (r"pm\.cookies\.all\(", "bru.cookies.all("),
    (r"pm\.cookies\.idx\(", "bru.cookies.idx("),
    (r"pm\.cookies\.count\(", "bru.cookies.count("),
    (r"pm\.cookies\.indexOf\(", "bru.cookies.indexOf("),
    (r"pm\.cookies\.find\(", "bru.cookies.find("),
    (r"pm\.cookies\.filter\(", "bru.cookies.filter("),
    (r"pm\.cookies\.each\(", "bru.cookies.each("),
    (r"pm\.cookies\.map\(", "bru.cookies.map("),
    (r"pm\.cookies\.reduce\(", "bru.cookies.reduce("),
    (r"pm\.cookies\.add\(", "bru.cookies.add("),
    (r"pm\.cookies\.append\(", "bru.cookies.append("),
    (r"pm\.cookies\.upsert\(", "bru.cookies.upsert("),
    (r"pm\.cookies\.prepend\(", "bru.cookies.add("),
    (r"pm\.cookies\.insert\(", "bru.cookies.add("),
    (r"pm\.cookies\.insertAfter\(", "bru.cookies.add("),
];

/// The table as JS compiles it: each `pm\.` row is followed by its
/// `postman\.` twin, and a pattern that repeats keeps its first place.
fn compiled() -> &'static [(Regex, &'static str)] {
    static CELL: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    CELL.get_or_init(|| {
        let mut patterns: Vec<(String, &'static str)> = Vec::new();
        let mut add = |pattern: String, replacement: &'static str| {
            if let Some(slot) = patterns.iter_mut().find(|(p, _)| *p == pattern) {
                slot.1 = replacement;
            } else {
                patterns.push((pattern, replacement));
            }
        };
        for (pattern, replacement) in TABLE {
            add((*pattern).to_owned(), replacement);
            if let Some(rest) = pattern.strip_prefix(r"pm\.") {
                add(format!(r"postman\.{rest}"), replacement);
            }
        }
        patterns
            .into_iter()
            .map(|(p, r)| (Regex::new(&p).expect("translation pattern"), r))
            .collect()
    })
}

/// Bruno's `processRegexReplacement`.
pub fn postman_to_bruno(code: &str) -> String {
    let mut code = code.to_owned();
    for (regex, replacement) in compiled() {
        if regex.is_match(&code) {
            code = regex.replace_all(&code, *replacement).into_owned();
        }
    }
    code
}

/// The one-to-one rows of the table, reversed, for Export to Postman
/// (Bruno's desktop app uses an AST translator here and leaves a script
/// as it is when that fails).
const REVERSE: &[(&str, &str)] = &[
    ("bru.getEnvVar(", "pm.environment.get("),
    ("bru.setEnvVar(", "pm.environment.set("),
    ("bru.getVar(", "pm.variables.get("),
    ("bru.setVar(", "pm.variables.set("),
    ("bru.interpolate(", "pm.variables.replaceIn("),
    ("bru.getCollectionVar(", "pm.collectionVariables.get("),
    ("bru.setCollectionVar(", "pm.collectionVariables.set("),
    ("bru.hasCollectionVar(", "pm.collectionVariables.has("),
    ("bru.deleteCollectionVar(", "pm.collectionVariables.unset("),
    ("bru.getGlobalEnvVar(", "pm.globals.get("),
    ("bru.setGlobalEnvVar(", "pm.globals.set("),
    ("bru.deleteEnvVar(", "pm.environment.unset("),
    ("bru.runner.setNextRequest(", "pm.execution.setNextRequest("),
    ("bru.runner.skipRequest()", "pm.execution.skipRequest()"),
    (
        "bru.runner.stopExecution()",
        "pm.execution.setNextRequest(null)",
    ),
    ("bru.getEnvName()", "pm.environment.name"),
    ("res.getStatus()", "pm.response.code"),
    ("res.getResponseTime()", "pm.response.responseTime"),
    ("res.getHeaders()", "pm.response.headers"),
    ("res.getHeader(", "pm.response.headers.get("),
    ("res.getBody()", "pm.response.json()"),
    ("req.getUrl()", "pm.request.url.toString()"),
    ("req.getMethod()", "pm.request.method"),
    ("req.getName()", "pm.info.requestName"),
    ("req.getHeaders()", "pm.request.headers"),
    ("req.setHeader(", "pm.request.headers.upsert("),
    ("test(", "pm.test("),
    ("expect(", "pm.expect("),
];

/// bru.* → pm.* by the reversed table, leaving `pm.`-prefixed text alone.
pub fn bruno_to_postman(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut rest = code;
    'scan: while !rest.is_empty() {
        let prev = out.chars().last();
        let boundary =
            prev.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '$' || c == '.'));
        if boundary {
            for (from, to) in REVERSE {
                if let Some(tail) = rest.strip_prefix(from) {
                    out.push_str(to);
                    rest = tail;
                    continue 'scan;
                }
            }
        }
        let c = rest.chars().next().expect("non-empty");
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_order_matches_js() {
        assert_eq!(
            postman_to_bruno("pm.environment.get('a'); postman.setEnvironmentVariable('b', 1)"),
            "bru.getEnvVar('a'); bru.setEnvVar('b', 1)"
        );
        assert_eq!(
            postman_to_bruno("pm.setNextRequest(null); pm.setNextRequest('null')"),
            "bru.runner.stopExecution(); bru.runner.setNextRequest('null')"
        );
        assert_eq!(
            postman_to_bruno("tests['ok'] = responseCode.code === 200;"),
            "test(\"ok\", function() { expect(Boolean(responseCode.code === 200)).to.be.true; });"
        );
        assert_eq!(
            postman_to_bruno("pm.environment.has('x')"),
            "bru.getEnvVar('x') !== undefined && bru.getEnvVar('x') !== null"
        );
        // `pm.response.size()` runs before `.body`, as in JS.
        assert_eq!(
            postman_to_bruno("pm.response.size().body"),
            "res.getSize().body"
        );
    }

    #[test]
    fn reverse_translation() {
        assert_eq!(
            bruno_to_postman("test('ok', () => expect(res.getStatus()).to.equal(200)); bru.setEnvVar('a', 1);"),
            "pm.test('ok', () => pm.expect(pm.response.code).to.equal(200)); pm.environment.set('a', 1);"
        );
        assert_eq!(
            bruno_to_postman("mytest(1); x.expect(2)"),
            "mytest(1); x.expect(2)"
        );
    }
}
