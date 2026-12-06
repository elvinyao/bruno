import { flattenItems } from 'utils/collections';
import { normalizePath } from 'utils/common/path';

export const groupFiles = (files = []) => ({
  conflicts: files.filter((file) => file.conflicted),
  staged: files.filter((file) => !file.conflicted && file.staged),
  changes: files.filter((file) => !file.conflicted && file.unstaged)
});

// Windows paths (drive letter or UNC) ignore case, and git's realpath may spell a folder differently from the
// path a collection was opened with. Paths are compared in this form, never displayed in it.
const toComparablePath = (p) => {
  const normalized = normalizePath(p);
  return /^[a-z]:\//i.test(normalized) || normalized.startsWith('//') ? normalized.toLowerCase() : normalized;
};

// The main process reports the repo root as a real path (macOS: /private/var/...), while collections keep the
// path they were opened with. Deriving the root from the panel's own path keeps both on the same spelling.
export const getRepoRootInAppPaths = (targetPath, scope) => {
  const target = normalizePath(targetPath);
  if (!scope || scope === '.') return target;
  return toComparablePath(target).endsWith(toComparablePath(`/${scope}`)) ? target.slice(0, -(scope.length + 1)) : target;
};

const isInsideFolder = (candidate, folder) => {
  const candidatePath = toComparablePath(candidate);
  return candidatePath === folder || candidatePath.startsWith(`${folder}/`);
};

export const countUnsavedDraftsInRepo = (collections = [], repoRoot) => {
  if (!repoRoot) return 0;
  const root = toComparablePath(repoRoot);
  return collections
    .filter((collection) => collection.pathname && isInsideFolder(collection.pathname, root))
    .reduce((count, collection) => {
      const itemDrafts = flattenItems(collection.items).filter((item) => item.draft).length;
      return count + itemDrafts + (collection.draft ? 1 : 0);
    }, 0);
};

// Index stage 2 is "current" and stage 3 "incoming"; what each means depends on the operation that stopped.
export const conflictLabels = (operation) => {
  if (operation === 'rebase') {
    return { current: 'the branch you are rebasing onto', incoming: 'your commit being replayed' };
  }
  if (operation === 'merge') {
    return { current: 'your branch', incoming: 'the branch being merged' };
  }
  return { current: 'your working tree', incoming: 'the stash' };
};

export const STATUS_LABELS = {
  'A': 'Added',
  'M': 'Modified',
  'D': 'Deleted',
  'R': 'Renamed',
  '?': 'Untracked'
};
