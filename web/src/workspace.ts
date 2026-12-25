import { createContext, useContext, useEffect, useRef, useState } from 'react';
import { useInfiniteQuery, useMutation, useQueryClient, type InfiniteData, type QueryKey } from '@tanstack/react-query';
import { ApiError, type Client, type Message, type Snapshot } from './api';

export type Space = Snapshot & {
  thread: string;
  api: Client;
  inbox: Message[];
  showMessage: (id: string) => void;
  name: (actor: string) => string;
};
export const Workspace = createContext<Space | null>(null);

export function useSpace() {
  const space = useContext(Workspace);
  if (!space) throw new Error('Select a thread first.');
  return space;
}

export function useCommand<T, Input = void>(run: (input: Input) => Promise<T>, done?: (result: T) => void) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: run,
    onError: async error => {
      if (error instanceof ApiError && error.status === 409) {
        await client.invalidateQueries({ queryKey: ['snapshot'] });
      }
    },
    onSuccess: result => {
      done?.(result);
      void client.invalidateQueries({ queryKey: ['snapshot'] });
    },
  });
}

export function usePages<T, Cursor extends string | number>(
  key: QueryKey,
  load: (before: Cursor | undefined, signal: AbortSignal) => Promise<T[]>,
  next: (page: T[]) => Cursor | undefined,
  seed?: T[],
) {
  const { thread } = useSpace();
  return useInfiniteQuery<T[], Error, InfiniteData<T[]>, QueryKey, { before?: Cursor }>({
    queryKey: ['thread', thread, ...key],
    initialPageParam: {},
    queryFn: ({ pageParam: { before }, signal }) => before === undefined && seed ? seed : load(before, signal),
    getNextPageParam: page => {
      const before = next(page);
      return before === undefined ? undefined : { before };
    },
    initialData: seed && { pageParams: [{}], pages: [seed] },
    staleTime: Infinity,
  });
}

export function useLive(token: string, seq: number | undefined) {
  const client = useQueryClient();
  const [live, setLive] = useState(false);
  const latest = useRef(seq);
  const ready = seq !== undefined;
  useEffect(() => {
    latest.current = seq;
  }, [seq]);

  useEffect(() => {
    if (!ready) return;
    let socket: WebSocket;
    let retry: number;
    let pending: number | undefined;
    let delay = 1000;
    let closed = false;

    function connect() {
      const url = new URL('/ws', location.href);
      url.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
      socket = new WebSocket(url);
      socket.onopen = () => {
        if (closed) return;
        socket.send(JSON.stringify({ token, after: latest.current }));
        setLive(true);
      };
      socket.onmessage = event => {
        delay = 1000;
        if (JSON.parse(event.data).seq <= (latest.current ?? 0) || pending !== undefined) return;
        pending = window.setTimeout(() => {
          pending = undefined;
          void client.invalidateQueries({ queryKey: ['snapshot'] });
        }, 120);
      };
      socket.onclose = () => {
        if (closed) return;
        setLive(false);
        retry = window.setTimeout(connect, delay);
        delay = Math.min(delay * 2, 30000);
      };
    }
    connect();
    return () => {
      closed = true;
      window.clearTimeout(retry);
      window.clearTimeout(pending);
      socket.close();
    };
  }, [client, ready, token]);
  return ready && live;
}
