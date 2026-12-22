QA B14b fixtures: the expected outputs were produced by running Bruno's own
`packages/bruno-electron/src/utils/workspace-config.js` under node, with its
requires stubbed (`gen.js`, `git.js`; js-yaml is replaced by JSON.parse, so
the scenario workspace.yml files are written as JSON, which is valid YAML):

    node gen.js ../../../packages/bruno-electron/src/utils/workspace-config.js cases.json > expected.json
    node git.js ../../../packages/bruno-electron/src/utils/workspace-config.js gitscen.json rel.json > gitexp.json
