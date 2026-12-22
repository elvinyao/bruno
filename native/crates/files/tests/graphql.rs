use bruno_files::{Document, Graphql, Request, Result};
use std::fs;

const BRU: &str = r#"meta {
  name: Lookup
  type: graphql
  seq: 2
}

post {
  url: {{base}}/graphql
  body: graphql
  auth: inherit
}

body:graphql {
  query Person($id: ID!) {
    person(id: $id) { name }
  }
}

body:graphql:vars {
  {"id":"{{id}}"}
}

docs {
  # untouched
}
"#;

const YAML: &str = r#"info:
  type: graphql
  name: Lookup
graphql:
  url: '{{base}}/graphql'
  auth: inherit
  body:
    query: |-
      query Person($id: ID!) {
        person(id: $id) { name }
      }
    variables: |-
      {"id":"{{id}}"}
docs: |
  # untouched
"#;

#[test]
fn graphql_fixture_edits_preserve_other_data() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for (file, source) in [("lookup.bru", BRU), ("lookup.yml", YAML)] {
        let path = dir.path().join(file);
        let crlf = source.replace('\n', "\r\n");
        fs::write(&path, &crlf)?;
        let mut doc = Document::open(&path)?;
        assert_eq!(doc.render()?, crlf);
        assert_eq!(doc.request.auth_type, "inherit");
        assert_eq!(doc.request.method, "POST");
        assert_eq!(doc.request.body_type, "graphql");
        let body = &mut doc.request.graphql;
        assert_eq!(
            body.query,
            "query Person($id: ID!) {\n  person(id: $id) { name }\n}"
        );
        assert_eq!(body.variables, r#"{"id":"{{id}}"}"#);
        body.query.push_str("\nquery Other { __typename }");
        body.variables = "{\n  \"id\": 3\n}".into();
        body.operation_name = "Other".into();
        doc.request.tests = "test('ok', () => expect(res.status).to.equal(200))".into();
        doc.save()?;
        assert_eq!(Document::open(&path)?.request, doc.request);
        assert!(fs::read_to_string(&path)?.contains("  # untouched\r\n"));
        doc.request.graphql.variables.clear();
        doc.request.graphql.operation_name.clear();
        doc.save()?;
        assert_eq!(Document::open(&path)?.request, doc.request);
    }
    Ok(())
}

#[test]
fn graphql_create_and_convert() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for file in ["new.bru", "new.yaml"] {
        let path = dir.path().join(file);
        let req = Request {
            name: "GraphQL".into(),
            method: "POST".into(),
            url: "http://localhost/graphql".into(),
            body_type: "graphql".into(),
            graphql: Graphql {
                query: "query One { a }\nquery Two { b }\n".into(),
                variables: "{}".into(),
                operation_name: "Two".into(),
            },
            ..Default::default()
        };
        let mut doc = Document::create(&path, req.clone())?;
        assert_eq!(Document::open(&path)?.request, req);
        assert!(doc.render()?.contains("graphql"));
        doc.request.graphql = Graphql::default();
        doc.request.body_type = "json".into();
        doc.request.body = "{}".into();
        doc.save()?;
        assert_eq!(Document::open(&path)?.request, doc.request);
        doc.request = req;
        doc.save()?;
        // A .bru file keeps the JSON block as the JSON mode's own body.
        let mut expected = doc.request.clone();
        if file.ends_with(".bru") {
            expected.inactive_bodies.insert("json".into(), "{}".into());
        }
        assert_eq!(Document::open(&path)?.request, expected);
    }
    Ok(())
}

#[test]
fn graphql_yaml_variant_keeps_unselected_query() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("variants.yml");
    fs::write(
        &path,
        r#"info:
  type: graphql
graphql:
  url: http://localhost/graphql
  body:
    - name: first
      body:
        query: '{ a }'  # keep this
    - name: second
      selected: true
      body:
        query: '{ b }'
"#,
    )?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.graphql.query, "{ b }");
    doc.request.graphql.query = "{ c }".into();
    doc.request.graphql.variables = "{}".into();
    doc.save()?;
    assert!(fs::read_to_string(&path)?.contains("query: '{ a }'  # keep this"));
    assert_eq!(Document::open(&path)?.request, doc.request);
    Ok(())
}
