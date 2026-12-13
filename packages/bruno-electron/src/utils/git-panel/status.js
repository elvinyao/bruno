const { redactRemotes } = require('./auth');
const { listConflictStages } = require('./conflicts');
const { localGit, resolveRepo, getOperation, toGitError } = require('./repo');

const CONFLICT_PAIRS = new Set(['DD', 'AU', 'UD', 'UA', 'DU', 'AA', 'UU']);

const toStagedCode = (index) => {
  if (index === 'M' || index === 'T') return 'M';
  if (index === 'A' || index === 'C') return 'A';
  if (index === 'D') return 'D';
  if (index === 'R') return 'R';
  return null;
};

const toUnstagedCode = (index, workingDir) => {
  if (index === '?' || workingDir === '?') return '?';
  if (workingDir === 'M' || workingDir === 'T') return 'M';
  if (workingDir === 'D') return 'D';
  return null;
};

const toPanelFile = ({ path, from, index, working_dir: workingDir }) => {
  if (CONFLICT_PAIRS.has(`${index}${workingDir}`)) {
    return { path, staged: null, unstaged: null, conflicted: true };
  }
  const file = { path, staged: toStagedCode(index), unstaged: toUnstagedCode(index, workingDir), conflicted: false };
  if (from && from !== path) file.from = from;
  return file;
};

const hasHeadCommit = async (git) => {
  try {
    await git.raw(['rev-parse', '--verify', 'HEAD']);
    return true;
  } catch (error) {
    return false;
  }
};

const getPanelStatus = async (targetPath) => {
  const repo = await resolveRepo(targetPath);
  if (!repo) return { isRepo: false };
  const { repoRoot, scope } = repo;
  const git = localGit(repoRoot);

  try {
    const [scoped, whole, operation, remotes, hasCommits] = await Promise.all([
      git.status(['--', scope]),
      git.status(),
      getOperation(repoRoot),
      git.getRemotes(true),
      hasHeadCommit(git)
    ]);

    const outside = (name) => scope !== '.' && name !== scope && !name.startsWith(`${scope}/`);
    const allFiles = whole.files.map(toPanelFile);
    const files = scoped.files.map(toPanelFile);
    if (files.some((file) => file.conflicted)) {
      const conflicts = await listConflictStages(git, repoRoot, scope);
      for (const file of files) {
        if (file.conflicted) file.version = conflicts.get(file.path)?.version;
      }
    }
    return {
      isRepo: true,
      repoRoot,
      scope,
      hasCommits,
      branch: scoped.detached ? null : scoped.current,
      detached: scoped.detached,
      upstream: scoped.tracking || null,
      ahead: scoped.ahead,
      behind: scoped.behind,
      operation,
      repoHasTrackedChanges: whole.files.some((file) => file.index !== '?'),
      // a commit takes the whole index, so files staged elsewhere in the repo go in too
      stagedOutsideScope: allFiles.filter((file) => file.staged && (outside(file.path) || (file.from && outside(file.from)))).length,
      conflictsOutsideScope: allFiles.filter((file) => file.conflicted && outside(file.path)).length,
      files,
      remotes: redactRemotes(remotes)
    };
  } catch (error) {
    throw toGitError(error);
  }
};

module.exports = { getPanelStatus };
