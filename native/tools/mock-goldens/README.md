Goldens for the B17 mock server rule matcher.

`rule-cases.js` runs `@usebruno/mock-server`'s own `mock-rule-matcher.js`
(copy it and its `utils.js` next to the script) and prints every probe's
result; its output is `src/mock/testdata/rule_cases.json`.

    node rule-cases.js > ../../src/mock/testdata/rule_cases.json

`route-cases.js` holds `@usebruno/common`'s `extractMockRoutePath` and the
app's `buildDemoRequestFromRules` / `buildMockServerTryRequest` (copied
from their sources, types removed); its output is
`src/mock/testdata/route_cases.json`.
