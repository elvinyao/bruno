import { useCallback, useEffect, useState } from 'react';

/**
 * The `.env.<name>` file layered over `.env` for a collection, as the main process stores it, and
 * a setter that changes it there. The main process re-sends the merged process env itself.
 */
const useActiveDotEnvFile = (collectionPath) => {
  const [activeFile, setActiveFile] = useState(null);

  useEffect(() => {
    let current = true;
    window.ipcRenderer.invoke('renderer:dotenv-overlay:get', collectionPath)
      .then((filename) => {
        if (current) setActiveFile(filename);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [collectionPath]);

  const selectFile = useCallback(
    (filename) =>
      window.ipcRenderer.invoke('renderer:dotenv-overlay:set', collectionPath, filename).then(() => setActiveFile(filename)),
    [collectionPath]
  );

  return [activeFile, selectFile];
};

export default useActiveDotEnvFile;
