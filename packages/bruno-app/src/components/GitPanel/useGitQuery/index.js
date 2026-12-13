import { useCallback, useEffect, useState } from 'react';
import { formatIpcError } from 'utils/common/error';
import { invokeGit } from '../useGitPanel';

/**
 * Reads one Git panel query (`renderer:git-panel:<action>`) and re-reads it when the arguments
 * change or `reload` is called. A reply that arrives after the arguments changed is dropped.
 * `setData` replaces the data with the reply of a mutation that returns the new list.
 */
const useGitQuery = (action, args, fallbackError, refreshKey) => {
  const argsKey = JSON.stringify(args);
  const [result, setResult] = useState({ data: null, error: null });
  const [version, setVersion] = useState(0);

  useEffect(() => {
    let cancelled = false;
    setResult({ data: null, error: null });
    invokeGit(action, JSON.parse(argsKey))
      .then((data) => !cancelled && setResult({ data, error: null }))
      .catch((err) => !cancelled && setResult({ data: null, error: formatIpcError(err) || fallbackError }));
    return () => {
      cancelled = true;
    };
  }, [action, argsKey, fallbackError, version, refreshKey]);

  const reload = useCallback(() => setVersion((v) => v + 1), []);
  const setData = useCallback((data) => setResult({ data, error: null }), []);

  return { data: result.data, error: result.error, reload, setData };
};

export default useGitQuery;
