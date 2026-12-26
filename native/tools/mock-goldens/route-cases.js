const extractMockRoutePath = (rawUrl, { preserveTemplateVars = false } = {}) => {
  if (!rawUrl) {
    return '/';
  }

  let cleaned = String(rawUrl).trim();
  cleaned = cleaned.replace(/^\{\{[^}]+\}\}/, '');

  if (cleaned.startsWith('http://') || cleaned.startsWith('https://')) {
    try {
      cleaned = new URL(cleaned).pathname;
    } catch {
      const withoutScheme = cleaned.replace(/^https?:\/\//, '');
      const slashIndex = withoutScheme.indexOf('/');
      cleaned = slashIndex === -1 ? '/' : withoutScheme.slice(slashIndex);
      const qIndex = cleaned.indexOf('?');
      if (qIndex !== -1) {
        cleaned = cleaned.substring(0, qIndex);
      }
    }
  } else {
    const ipHostMatch = cleaned.match(/^(?:\d{1,3}\.){3}\d{1,3}(?::\d+)?(\/[^?#]*)?/);
    if (ipHostMatch) {
      cleaned = ipHostMatch[1] || '/';
    } else {
      const domainHostMatch = cleaned.match(/^(?:[a-zA-Z0-9-]+\.)+[a-zA-Z0-9-]+(?::\d+)?(\/[^?#]*)?/);
      if (domainHostMatch) {
        cleaned = domainHostMatch[1] || '/';
      } else {
        const bareHostMatch = cleaned.match(/^[a-zA-Z0-9-]+:\d+(\/[^?#]*)?/);
        if (bareHostMatch) {
          cleaned = bareHostMatch[1] || '/';
        }
      }
    }

    const qIndex = cleaned.indexOf('?');
    if (qIndex !== -1) {
      cleaned = cleaned.substring(0, qIndex);
    }
  }

  if (preserveTemplateVars) {
    cleaned = cleaned.replace(/%7B%7B([^%]+)%7D%7D/gi, '{{$1}}');
  } else {
    cleaned = cleaned.replace(/\{\{([^}]+)\}\}/g, ':$1');
  }

  if (!cleaned.startsWith('/')) {
    cleaned = `/${cleaned}`;
  }
  if (cleaned.length > 1 && cleaned.endsWith('/')) {
    cleaned = cleaned.slice(0, -1);
  }
  cleaned = cleaned.replace(/\/+/g, '/');

  return cleaned || '/';
};


// Mirrors the main process rule matcher's path semantics: `$.a.b` walks
// dot-separated object keys.
const setJsonPathValue = (target, jsonPath, value) => {
  const segments = String(jsonPath || '').replace(/^\$\.?/, '').split('.').filter(Boolean);

  if (!segments.length) {
    return;
  }

  let current = target;
  segments.slice(0, -1).forEach((segment) => {
    if (typeof current[segment] !== 'object' || current[segment] === null) {
      current[segment] = {};
    }
    current = current[segment];
  });

  current[segments[segments.length - 1]] = value;
};

// Expand common tokens into a literal the matcher will accept.
// Unrecognized patterns fall through to the raw value in demoValueForMatches.
const buildRegexSample = (pattern) => String(pattern)
  .replace(/^\^|\$$/g, '')
  .replace(/\\d(?:\{(\d+)\})?/g, (_, n) => '1'.repeat(Number(n) || 1))
  .replace(/\\(.)/g, '$1')
  .replace(/\(([^)|]*)(?:\|[^)]*)?\)/g, '$1')
  .replace(/\[([^\]]+)\](?:\{(\d+)\})?/g, (_, chars, n) => (
    (chars.startsWith('^') ? 'a' : chars[0]).repeat(Number(n) || 1)
  ))
  .replace(/[?*+]/g, '');

// The stored value of a 'matches' rule is a regex pattern, which usually does
// not satisfy itself, generate a sample the matcher will accept.
const demoValueForMatches = (pattern) => {
  let regex;
  try {
    regex = new RegExp(pattern);
  } catch {
    return pattern;
  }

  for (const candidate of [buildRegexSample(pattern), pattern]) {
    if (regex.test(candidate)) {
      return candidate;
    }
  }

  return pattern;
};

const numericOrNull = (value) => {
  if (value == null || String(value).trim() === '' || isNaN(value)) {
    return null;
  }
  return Number(value);
};

const patternOf = (value) => {
  const text = value || '';
  if (text.startsWith('/') && text.endsWith('/') && text.length > 1) {
    return text.slice(1, -1);
  }
  return text;
};

const listItems = (value) => (value || '').replace(/^\[|\]$/g, '').split(',').map((item) => item.trim());

const firstListItem = (value) => listItems(value)[0];

// Samples are strings for headers and query params. Body rules convert a few of them to JSON types.
const demoValueForCondition = (condition) => {
  const operator = condition.operator;
  const raw = condition.value || '';

  if (operator === 'not_equals' || operator === 'notEquals' || operator === 'neq' || operator === 'isEmpty') {
    return '';
  }

  if (operator === 'isNotEmpty' || operator === 'isDefined' || operator === 'isString' || operator === 'isNotNull') {
    return 'value';
  }

  if (operator === 'matches' || operator === 'regex') {
    return demoValueForMatches(patternOf(raw));
  }

  if (operator === 'notMatches') {
    const pattern = patternOf(raw);
    return ['', 'a', 'value'].find((sample) => {
      try {
        return !new RegExp(pattern).test(sample);
      } catch {
        return false;
      }
    }) || 'a';
  }

  if (operator === 'gt') {
    const number = numericOrNull(raw);
    return number == null ? '1' : String(number + 1);
  }

  if (operator === 'lt') {
    const number = numericOrNull(raw);
    return number == null ? '0' : String(number - 1);
  }

  if (operator === 'in') {
    return firstListItem(raw);
  }

  if (operator === 'notContains') {
    return ['other', 'sample', 'x'].find((sample) => !sample.includes(raw)) || '';
  }

  if (operator === 'notIn') {
    const excluded = listItems(raw).flatMap((item) => [item, item.replace(/^(["'])(.*)\1$/, '$2')]);
    return ['other', 'sample', 'x'].find((sample) => !excluded.includes(sample)) || '';
  }

  if (operator === 'length') {
    const number = numericOrNull(raw);
    return 'x'.repeat(number > 0 ? number : 0);
  }

  if (operator === 'between') {
    return firstListItem(raw);
  }

  if (operator === 'isNumber') {
    return '1';
  }

  if (operator === 'isBoolean' || operator === 'isTruthy') {
    return 'true';
  }

  if (operator === 'isFalsy') {
    return 'false';
  }

  if (operator === 'isNull') {
    return 'null';
  }

  if (operator === 'isJson') {
    return '{"ok":true}';
  }

  if (operator === 'isArray') {
    return '["value"]';
  }

  return raw;
};

const demoBodyValue = (condition) => {
  const operator = condition.operator;
  if (operator === 'isNull') return null;
  if (operator === 'isBoolean' || operator === 'isTruthy') return true;
  if (operator === 'isFalsy') return false;
  if (operator === 'isArray') return ['value'];
  if (operator === 'isJson') return { ok: true };

  const sample = demoValueForCondition(condition);
  if (['isNumber', 'gt', 'lt', 'gte', 'lte', 'between'].includes(operator)) {
    const number = numericOrNull(sample);
    return number === null ? sample : number;
  }
  return sample;
};

const includeInDemo = (condition) => condition.operator !== 'isUndefined';

const fillPathParams = (url, pathCondition) => url.split('/').map((segment) => {
  if (!segment.startsWith(':')) {
    return segment;
  }
  const condition = pathCondition.find((item) => item.key === segment.slice(1));
  return condition ? encodeURIComponent(demoValueForCondition(condition)) : segment;
}).join('/');

const getMockRoutePathParamNames = (url) => [...new Set(
  extractMockRoutePath(url)
    .split('/')
    .filter((segment) => segment.length > 1 && segment.startsWith(':'))
    .map((segment) => segment.slice(1))
)];

const buildDemoRequestFromRules = (request, rules) => {
  const conditions = (rules?.conditions || []).filter((condition) => condition?.key);

  const headers = conditions
    .filter((condition) => condition.target === 'header' && includeInDemo(condition))
    .map((condition) => ({ name: condition.key, value: demoValueForCondition(condition), enabled: true }));

  const params = conditions
    .filter((condition) => condition.target === 'query' && includeInDemo(condition))
    .map((condition) => ({ name: condition.key, value: demoValueForCondition(condition), type: 'query', enabled: true }));

  const bodyConditions = conditions.filter((condition) => condition.target === 'body' && includeInDemo(condition));
  const pathConditions = conditions.filter((condition) => condition.target === 'path' && includeInDemo(condition));
  let body = null;
  if (bodyConditions.length) {
    const bodyObject = {};
    bodyConditions.forEach((condition) => setJsonPathValue(bodyObject, condition.key, demoBodyValue(condition)));
    body = { mode: 'json', content: JSON.stringify(bodyObject, null, 2) };
    if (body?.mode === 'json' && body?.content) {
      body.json = JSON.parse(body.content);
    }
  }

  return {
    url: fillPathParams(extractMockRoutePath(request?.url || '/'), pathConditions),
    method: (request?.method || 'GET').toUpperCase(),
    headers,
    params,
    pathParams: pathConditions.map((condition) => ({ name: condition.key, value: demoValueForCondition(condition) })),
    body
  };
};


const buildMockServerTryUrl = ({
  port,
  requestUrl,
  params = []
}) => {
  let path = extractMockRoutePath(requestUrl);
  const query = (params || [])
    .filter((param) => param?.enabled !== false && param?.name)
    .map((param) => `${encodeURIComponent(param.name)}=${encodeURIComponent(param.value || '')}`)
    .join('&');

  if (query) {
    path += path.includes('?') ? `&${query}` : `?${query}`;
  }

  return `http://localhost:${port}${path}`;
};

const buildMockServerTryRequest = ({
  port,
  request
}) => {
  const url = buildMockServerTryUrl({
    port,
    requestUrl: request?.url,
    params: request?.params
  });
  const method = (request?.method || 'GET').toUpperCase();
  const headers = (request?.headers || [])
    .filter((header) => header?.enabled !== false && header?.name)
    .reduce((acc, header) => {
      acc[header.name] = header.value || '';
      return acc;
    }, {});
  const body = request?.body;
  let requestBody = null;

  if (body?.mode === 'json' && body.json) {
    requestBody = body.json;
    if (!headers['Content-Type'] && !headers['content-type']) {
      headers['Content-Type'] = 'application/json';
    }
  } else if (body?.mode === 'text' && body.text) {
    requestBody = body.text;
    if (!headers['Content-Type'] && !headers['content-type']) {
      headers['Content-Type'] = 'text/plain';
    }
  }

  return {
    url,
    method,
    headers,
    body: requestBody
  };
};


const urls = ['', '/', 'users', '/users/', '//a//b/', 'https://api.example.com/users/{{id}}?x=1', 'http://localhost:3000', '{{baseUrl}}/users/{{id}}', '{{host}}', 'api.example.com:8080/v1/items?q=1', '127.0.0.1:4000/health#x', 'localhost:4000/a', 'localhost/a', '/a b/c', 'https://x.com/a%20b/ü', ' /trim/ ', '/users/:id/posts', 'http://[bad/url/x?y'];
const routes = urls.map((u) => [u, extractMockRoutePath(u)]);
const rules = [
  { conditions: [{ target: 'header', key: 'x-mode', operator: 'eq', value: 'fast' }, { target: 'query', key: 'page', operator: 'gt', value: '3' }, { target: 'path', key: 'id', operator: 'matches', value: '^\\d{3}$' }, { target: 'body', key: '$.user.age', operator: 'between', value: '18,65' }, { target: 'body', key: '$.user.ok', operator: 'isTruthy', value: '' }, { target: 'body', key: 'user.tags', operator: 'isArray', value: '' }, { target: 'header', key: 'x-skip', operator: 'isUndefined', value: '' }] },
  { conditions: [{ target: 'query', key: 'q', operator: 'notIn', value: '[other, "sample"]' }, { target: 'query', key: 'n', operator: 'length', value: '4' }, { target: 'header', key: 'h', operator: 'notMatches', value: '/^$/' }, { target: 'header', key: 'k', operator: 'lt', value: 'abc' }, { target: 'path', key: 'slug', operator: 'in', value: 'a b,c' }, { target: 'body', key: '$.n', operator: 'isNumber', value: '' }, { target: 'body', key: '$.x', operator: 'isNull', value: '' }, { target: 'header', key: 'm', operator: 'matches', value: '(abc|def)-[a-z]{2}' }, { target: 'header', key: 'c', operator: 'notContains', value: 'oth' }] },
  { conditions: [] },
];
const demos = ['https://api.x.com/users/{{id}}/posts/{{slug}}', '/users/{{id}}/posts/:slug'].flatMap((url) => rules.map((r) => buildDemoRequestFromRules({ url, method: 'post' }, r)));
const tries = demos.map((d) => buildMockServerTryRequest({ port: 4010, request: d }));
console.log(JSON.stringify({ routes, rules, demos, tries }));
