const { localGit, requireRepo, runLocked, toGitError, assertSafeArg, assertBranchName } = require('./repo');

const parseTrack = (track) => ({
  ahead: Number((track.match(/ahead (\d+)/) || [])[1] || 0),
  behind: Number((track.match(/behind (\d+)/) || [])[1] || 0)
});

const getCurrentBranch = async (git) => {
  try {
    return (await git.raw(['symbolic-ref', '--short', 'HEAD'])).trim();
  } catch (error) {
    // symbolic-ref fails only when HEAD is detached
    return null;
  }
};

const listBranches = async (targetPath) => {
  const { repoRoot } = await requireRepo(targetPath);
  const git = localGit(repoRoot);
  try {
    const output = await git.raw([
      'for-each-ref',
      '--format=%(refname)%00%(upstream:short)%00%(upstream)%00%(upstream:track,nobracket)',
      'refs/heads',
      'refs/remotes'
    ]);
    const local = [];
    const remote = [];
    output.split(/\r\n|\r|\n/).filter(Boolean).forEach((line) => {
      const [refname, upstream, upstreamRef, track] = line.split('\0');
      if (refname.startsWith('refs/heads/')) {
        local.push({
          name: refname.slice('refs/heads/'.length),
          upstream: upstream || null,
          upstreamRef: upstreamRef || null,
          ...parseTrack(track || '')
        });
      } else if (!refname.endsWith('/HEAD')) {
        remote.push(refname.slice('refs/remotes/'.length));
      }
    });
    return { current: await getCurrentBranch(git), local, remote };
  } catch (error) {
    throw toGitError(error);
  }
};

const createBranch = (targetPath, { name } = {}) =>
  runLocked(targetPath, async ({ git, repoRoot }) => {
    await assertBranchName(repoRoot, name);
    return git.raw(['checkout', '-b', name, '--']);
  });

const refExists = async (git, ref) => {
  try {
    await git.raw(['show-ref', '--verify', ref]);
    return true;
  } catch (error) {
    return false;
  }
};

// A remote branch with no local twin is checked out as a new local branch that tracks it.
const checkoutBranch = (targetPath, { name, remote, localName } = {}) =>
  runLocked(targetPath, async ({ git, repoRoot }) => {
    assertSafeArg(name, 'Branch name');
    if (!remote && await refExists(git, `refs/heads/${name}`)) {
      return git.raw(['checkout', name, '--']);
    }
    const remoteRef = `refs/remotes/${name}`;
    if (remote === false || !(await refExists(git, remoteRef))) {
      throw new Error(`Branch not found: ${name}`);
    }
    const branch = localName ?? name.slice(name.indexOf('/') + 1);
    await assertBranchName(repoRoot, branch);
    const localRef = `refs/heads/${branch}`;
    if (await refExists(git, localRef)) {
      const upstream = await git.raw(['for-each-ref', '--format=%(upstream)', localRef]);
      if (upstream.trim() !== remoteRef) {
        throw new Error(`${branch} does not track ${name}. Choose another local branch name.`);
      }
      return git.raw(['checkout', branch, '--']);
    }
    return git.raw(['checkout', '-b', branch, '--track', remoteRef, '--']);
  });

const deleteBranch = (targetPath, { name, force = false } = {}) =>
  runLocked(targetPath, async ({ git }) => {
    assertSafeArg(name, 'Branch name');
    if ((await getCurrentBranch(git)) === name) {
      throw new Error('Switch to another branch before deleting this one');
    }
    return git.raw(['branch', force ? '-D' : '-d', name]);
  });

module.exports = { listBranches, createBranch, checkoutBranch, deleteBranch };
