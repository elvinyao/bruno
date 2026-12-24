use super::*;
use crate::grpc::{collection::Collection, Document};
use std::{fs, sync::mpsc};

#[tokio::test]
async fn yaml_message_snapshots_and_follow_up_variables() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("stream.yml");
    fs::write(
        &path,
        r#"
info: {name: Stream, type: grpc}
grpc:
  url: "{{host}}"
  method: /example/Watch
  methodType: server-streaming
  metadata: [{name: remove, value: old}]
runtime:
  variables: [{name: host, value: "grpc://localhost:50051"}]
  scripts:
    - type: grpc:before-call-start
      disabled: true
      code: "throw new Error('disabled')"
    - type: grpc:before-call-start
      code: |
        test('raw URL', () => expect(bru.grpc.request.url).to.equal('{{host}}'));
        bru.grpc.request.metadata.remove('Remove');
        bru.grpc.request.metadata.upsert('x-id', '{{id}}');
        bru.setEnvVar('id', '123');
    - type: grpc:after-message-receive
      code: |
        const response = bru.grpc.response;
        const seen = Number(bru.getVar('seen') || 0) + 1;
        bru.setVar('seen', String(seen));
        test('snapshot ' + seen, () => {
          expect(response.messages.count()).to.equal(seen);
          expect(response.message.data.id).to.equal(seen);
          expect(response.trailers.count()).to.equal(0);
          expect(response.duration).to.be.undefined;
        });
        if (seen === 1) throw new Error('first reply failed');
    - type: grpc:after-call-end
      code: |
        const replies = bru.grpc.response.messages;
        test('both replies', () => expect(replies.map(m => m.data.id)).to.eql([1, 2]));
        bru.setCollectionVar('last', String(replies.get(1).data.id));
        bru.deleteEnvVar('remove');
    - type: tests
      code: |
        console.log('finished');
        test('intentional failure', () => expect(bru.grpc.response.statusCode).to.equal(99));
"#,
    )?;
    let mut req = Document::open(&path)?.request;
    let mut state = Collection::default().resolve(&mut req)?;
    state.env.insert("remove".into(), "old".into());
    let session = Session::default();
    let (tx, rx) = mpsc::channel();
    let mut hooks = Hooks::new(state.clone(), session.clone(), tx.clone());
    hooks.begin(&mut req).await?;
    assert_eq!(req.url, "grpc://localhost:50051");
    assert_eq!(req.metadata.len(), 1);
    assert_eq!(req.metadata[0].value, "123");
    for id in 1..=2 {
        hooks.received(&req, json!({"id":id})).await;
    }
    hooks.end(&req, &Ok(())).await;
    let mut totals = (0, 0, 0);
    let mut log = String::new();
    for event in rx.try_iter() {
        if let Event::Script {
            passed,
            failed,
            error,
            text,
            ..
        } = event
        {
            log.push_str(&text);
            totals.0 += passed;
            totals.1 += failed;
            totals.2 += usize::from(error);
        }
    }
    assert_eq!(totals, (4, 1, 1), "{log}");
    assert!(log.contains("Message 1: first reply failed"));
    assert!(log.contains("FAIL  intentional failure"));
    assert!(log.contains("finished"));

    state.scopes.request.clear();
    let follow_up = Hooks::new(state, session, tx);
    assert_eq!(
        interpolate("{{id}}/{{seen}}/{{last}}", &follow_up.vars()),
        "123/2/2"
    );
    assert!(!follow_up.vars().contains_key("remove"));
    assert!(!follow_up.vars().contains_key("host"));
    Ok(())
}

#[tokio::test]
async fn bru_aborts_before_call_but_keeps_explicit_writes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("abort.bru");
    fs::write(
        &path,
        r#"meta {
  name: Abort
  type: grpc
}
grpc {
  url: {{host}}
}
script:grpc:before-call-start {
  bru.setVar('reached', 'yes');
  throw new Error('beforeCallStart exploded');
}
tests {
  test('unreachable', () => {});
}
"#,
    )?;
    let mut request = Document::open(&path)?.request;
    assert!(request.scripts.contains_key("tests"));
    let (tx, rx) = mpsc::channel();
    let session = Session::default();
    let mut hooks = Hooks::new(State::default(), session.clone(), tx.clone());
    let error = hooks.begin(&mut request).await.unwrap_err();
    assert!(error.to_string().contains("beforeCallStart exploded"));
    assert!(matches!(
        rx.try_recv(),
        Ok(Event::Script { error: true, .. })
    ));
    assert_eq!(
        Hooks::new(State::default(), session, tx).vars()["reached"],
        "yes"
    );
    Ok(())
}
