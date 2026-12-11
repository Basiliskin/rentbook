import { useEffect, useState } from "react";
import { errorMessage } from "../ipc/contract";
import type { Call } from "../ipc/invoke";

type Release = () => void;

export interface LoadLimiter {
  acquire: () => Promise<Release>;
}

export function createLoadLimiter(max: number): LoadLimiter {
  let running = 0;
  const waiting: (() => void)[] = [];

  const release = () => {
    const next = waiting.shift();
    if (next) next();
    else running -= 1;
  };

  return {
    acquire: () =>
      new Promise<Release>((resolve) => {
        let released = false;
        const grant = () =>
          resolve(() => {
            if (released) return;
            released = true;
            release();
          });
        if (running < max) {
          running += 1;
          grant();
        } else {
          waiting.push(grant);
        }
      }),
  };
}

const unlimited: LoadLimiter = { acquire: () => Promise.resolve(() => undefined) };

interface BlobUrlOptions {
  limiter?: LoadLimiter;
  onFailure?: (message: string) => void;
}

// Pass documentId null to load nothing and drop any URL already made.
export function useDocumentBlobUrl(
  call: Call,
  documentId: number | null,
  mime: string,
  { limiter = unlimited, onFailure }: BlobUrlOptions = {},
): string | null {
  const [url, setUrl] = useState<string | null>(null);

  useEffect(() => {
    setUrl(null);
    if (documentId === null) return;
    let active = true;
    let created: string | null = null;
    let release: Release | null = null;
    const finish = () => {
      release?.();
      release = null;
    };

    void limiter.acquire().then((granted) => {
      release = granted;
      if (!active) return finish();
      call("view_document", { documentId })
        .then(
          (bytes) => {
            if (!active) return;
            created = URL.createObjectURL(new Blob([bytes], { type: mime }));
            setUrl(created);
          },
          (failure) => {
            if (active) onFailure?.(errorMessage(failure));
          },
        )
        .finally(finish);
    });

    return () => {
      active = false;
      finish();
      if (created !== null) URL.revokeObjectURL(created);
    };
  }, [call, documentId, mime, limiter, onFailure]);

  return url;
}
