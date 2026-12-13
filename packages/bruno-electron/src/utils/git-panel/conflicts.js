const fs = require('fs');
const { isUtf8 } = require('node:buffer');
const path = require('path');
const { localGit, runLocked, getOperation } = require('./repo');

// Index stage 2 is the side checked out when the operation stopped ("ours"), stage 3 the side being applied
// ("theirs"). During a rebase that means upstream and your commit, so the UI names them Current and Incoming.
const STAGE_BY_CHOICE = { current: 2, incoming: 3 };
const UNRESOLVED_MARKER = /^(<{7}|>{7})(\s|$)/m;

// -z keeps non-ASCII names unquoted, so they compare equal to the paths the status list sent.
const listUnmergedPaths = async (git) => {
  const output = await git.raw(['diff', '-z', '--name-only', '--diff-filter=U']);
  return output.split('\0').filter(Boolean);
};

// A rebase can stop twice at the same path between refreshes. Identify the conflict
// by all its index stages (including the base, file modes and missing sides).
const listConflictStages = async (git, repoRoot, pathspec) => {
  const output = await git.raw(['ls-files', '-u', '-z', '--', pathspec]);
  const conflicts = new Map();
  for (const entry of output.split('\0').filter(Boolean)) {
    const separator = entry.indexOf('\t');
    const filePath = entry.slice(separator + 1);
    const [mode, oid, stage] = entry.slice(0, separator).split(' ');
    if (!conflicts.has(filePath)) conflicts.set(filePath, { stages: {} });
    conflicts.get(filePath).stages[stage] = { mode, oid };
  }
  for (const [filePath, conflict] of conflicts) {
    conflict.version = JSON.stringify([repoRoot, filePath, conflict.stages]);
  }
  return conflicts;
};

// A deleted or text working copy may still have binary data on the other side.
const readConflict = async (git, fullPath, stages) => {
  const readStage = (stage) => stages[stage] ? git.showBuffer([stages[stage].oid]) : null;
  const current = await readStage(STAGE_BY_CHOICE.current);
  const incoming = await readStage(STAGE_BY_CHOICE.incoming);
  const content = fs.existsSync(fullPath) ? fs.readFileSync(fullPath) : null;
  const binary = [current, incoming, content].some((data) => data && (data.includes(0) || !isUtf8(data)));
  const asText = (data) => binary || !data ? null : data.toString('utf8');
  return {
    binary,
    hasCurrent: current !== null,
    hasIncoming: incoming !== null,
    content: asText(content),
    current: asText(current),
    incoming: asText(incoming)
  };
};

const isSymbolicLink = (fullPath) => {
  try {
    return fs.lstatSync(fullPath).isSymbolicLink();
  } catch (error) {
    if (error.code === 'ENOENT') return false;
    throw error;
  }
};

// Only paths git lists as unmerged are touched, never through a symlink (dangling ones included), and only under the repo.
const resolveConflictFilePath = (repoRoot, filePath) => {
  const fullPath = path.resolve(repoRoot, filePath);
  const parent = fs.realpathSync.native(path.dirname(fullPath));
  if (parent !== repoRoot && !parent.startsWith(`${repoRoot}${path.sep}`)) {
    throw new Error(`Path is outside the repository: ${filePath}`);
  }
  if (isSymbolicLink(fullPath)) {
    throw new Error(`Refusing to read or write through a symbolic link: ${filePath}`);
  }
  return fullPath;
};

const writeWithoutFollowingLinks = (fullPath, content) => {
  const flags = fs.constants.O_WRONLY | fs.constants.O_CREAT | fs.constants.O_TRUNC | (fs.constants.O_NOFOLLOW || 0);
  const fd = fs.openSync(fullPath, flags, 0o644);
  try {
    fs.writeFileSync(fd, content, 'utf8');
  } finally {
    fs.closeSync(fd);
  }
};

// The editor works in LF; a file that used CRLF keeps it, so resolving doesn't rewrite every line ending.
const matchLineEndings = (content, original) =>
  original && original.includes('\r\n') ? content.replace(/\r?\n/g, '\r\n') : content;

const withConflictFile = (targetPath, filePath, fn) =>
  runLocked(targetPath, async ({ git, repoRoot }) => {
    const conflict = (await listConflictStages(git, repoRoot, filePath)).get(filePath);
    if (!conflict) throw new Error(`Not a conflicted file: ${filePath}`);
    const fullPath = resolveConflictFilePath(repoRoot, filePath);
    return fn({ git, repoRoot, fullPath, conflict });
  }, { paths: [filePath] });

const getConflict = (targetPath, { path: filePath } = {}) =>
  withConflictFile(targetPath, filePath, async ({ git, repoRoot, fullPath, conflict }) => {
    return {
      path: filePath,
      version: conflict.version,
      operation: await getOperation(repoRoot),
      ...await readConflict(git, fullPath, conflict.stages)
    };
  });

const assertConflictVersion = (conflict, version) => {
  if (!version || conflict?.version !== version) {
    throw new Error('The conflict changed. Review the new conflict before resolving it.');
  }
};

const resolveConflict = (targetPath, { path: filePath, choice, content, version } = {}) =>
  withConflictFile(targetPath, filePath, async ({ git, repoRoot, fullPath, conflict }) => {
    assertConflictVersion(conflict, version);
    if (choice === 'content') {
      if (typeof content !== 'string') {
        throw new Error('Resolved content is required');
      }
      if (UNRESOLVED_MARKER.test(content)) {
        throw new Error('The file still has conflict markers (<<<<<<< or >>>>>>>)');
      }
      const { binary, content: original } = await readConflict(git, fullPath, conflict.stages);
      if (binary) {
        throw new Error('Choose a side to resolve a binary conflict');
      }
      // An external Git process can advance the rebase while the blobs load.
      const latest = await listConflictStages(git, repoRoot, filePath);
      assertConflictVersion(latest.get(filePath), version);
      writeWithoutFollowingLinks(fullPath, matchLineEndings(content, original));
      return git.raw(['add', '--', filePath]);
    }

    const stage = STAGE_BY_CHOICE[choice];
    if (!stage) {
      throw new Error('Choice must be "current", "incoming" or "content"');
    }
    // the chosen side deleted the file, so taking that side means deleting it
    if (!conflict.stages[stage]) {
      return git.raw(['rm', '-q', '--', filePath]);
    }
    await git.raw(['checkout', stage === 2 ? '--ours' : '--theirs', '--', filePath]);
    return git.raw(['add', '--', filePath]);
  });

const withOperation = (targetPath, fn) =>
  runLocked(targetPath, async ({ repoRoot }) => {
    const operation = await getOperation(repoRoot);
    if (!operation) {
      throw new Error('No merge or rebase in progress');
    }
    return fn(operation, repoRoot);
  });

const continueOperation = (targetPath) =>
  withOperation(targetPath, async (operation, repoRoot) => {
    const git = localGit(repoRoot, { GIT_EDITOR: 'true' });
    const unresolved = await listUnmergedPaths(git);
    if (unresolved.length) {
      throw new Error(`Resolve every conflict first: ${unresolved.join(', ')}`);
    }
    if (operation === 'rebase') {
      return git.raw(['rebase', '--continue']);
    }
    return git.raw(['commit', '--no-edit']);
  });

const abortOperation = (targetPath) =>
  withOperation(targetPath, (operation, repoRoot) => localGit(repoRoot).raw([operation, '--abort']));

module.exports = { listConflictStages, getConflict, resolveConflict, continueOperation, abortOperation };
