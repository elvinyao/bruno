const m = require('./mock-rule-matcher');
const ctx = {
  headers: { 'x-mode': 'fast', 'x-num': '42', 'x-bool': 'true', 'x-null': 'null', 'x-json': '{"a":1}', 'x-arr': '[1,2]', authorization: 'Bearer s3cret', 'x-empty': '' },
  query: { page: '2', tags: ['a', 'b'], filter: { status: 'open' }, q: 'hello world' },
  body: { user: { type: 'admin', age: 30, tags: ['x', 'y'], active: true, nothing: null, name: 'Ann', empty: '' }, list: [1, 2, 3], count: 0 },
  path: { id: '7', slug: 'my-post' }
};
const textCtx = { headers: {}, query: {}, body: '{"a":{"b":"c"}}', path: {} };
const ops = ['equals','eq','neq','notEquals','not_equals','gt','gte','lt','lte','in','notIn','contains','notContains','length','matches','regex','notMatches','startsWith','endsWith','between','isEmpty','isNotEmpty','isNull','isUndefined','isDefined','isTruthy','isFalsy','isJson','isNumber','isString','isBoolean','isArray','isNotNull'];
const probes = [
  ['header','x-mode','fast'],['header','X-Mode','fa'],['header','x-num','40'],['header','x-num','42'],['header','x-bool','true'],['header','x-null','null'],['header','x-json',''],['header','x-arr',''],['header','missing',''],['header','x-empty',''],['header','authorization','Bearer s3cret'],
  ['query','page','2'],['query','page','1,2,3'],['query','tags','a'],['query','filter',''],['query','q','/^hello/'],['query','q','[bad'],
  ['body','$.user.type','admin'],['body','$.user.age','25'],['body','$.user.age','20,40'],['body','user.tags','x'],['body','$.user.active','true'],['body','$.user.nothing',''],['body','$.user.name','3'],['body','$.user.empty',''],['body','$.list','[1, 2, 3]'],['body','$.count','0'],['body','$.user.missing',''],['body','$','x'],['body','$.user.name.length','3'],['body','$.list.1','2'],
  ['path','id','7'],['path','slug','post'],['path','id','"7"'],['path','none',''],
];
const out = [];
for (const [target, key, value] of probes) for (const operator of ops) {
  const condition = { target, key, operator, value };
  const d = m.evaluateConditionDetail(condition, ctx);
  out.push({ target, key, operator, value, pass: d.pass, actual: d.actual === undefined ? null : d.actual });
}
for (const operator of ['equals','contains','isJson']) {
  const d = m.evaluateConditionDetail({ target: 'body', key: '$.a.b', operator, value: 'c' }, textCtx);
  out.push({ text: true, target: 'body', key: '$.a.b', operator, value: 'c', pass: d.pass, actual: d.actual === undefined ? null : d.actual });
}
console.log(JSON.stringify({ ctx, textCtx, cases: out }));
