import { useEffect, useRef, useState } from 'react';
import { useDispatch } from 'react-redux';
import { mountCollection } from 'providers/ReduxStore/slices/collections/actions';
import { formatIpcError } from 'utils/common/error';

/**
 * The main process accepts Git calls only for collections it is watching, which starts when the
 * collection mounts. A Git tab restored after a restart can be shown before that, so it mounts the
 * collection once and reports 'ready', 'mounting' or 'failed'. A failed mount is not retried in a
 * loop: the tab shows the error instead.
 */
const useCollectionMount = (collection, needed) => {
  const dispatch = useDispatch();
  const attemptedUid = useRef(null);
  const [error, setError] = useState(null);
  const { uid, pathname, brunoConfig, mountStatus } = collection;

  useEffect(() => {
    if (!needed || mountStatus === 'mounted' || mountStatus === 'mounting' || attemptedUid.current === uid) {
      return;
    }
    attemptedUid.current = uid;
    Promise.resolve(dispatch(mountCollection({ collectionUid: uid, collectionPathname: pathname, brunoConfig })))
      .catch((err) => setError(formatIpcError(err) || 'Could not load the collection'));
  }, [needed, mountStatus, uid, pathname, brunoConfig, dispatch]);

  if (!needed || mountStatus === 'mounted') return { state: 'ready', error: null };
  if (error) return { state: 'failed', error };
  return { state: 'mounting', error: null };
};

export default useCollectionMount;
