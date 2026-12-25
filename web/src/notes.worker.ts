import { scan, type Results } from './notes';

let pages: AsyncGenerator<Results>;
self.onmessage = async (event: MessageEvent<{ files: File[]; query: string } | null>) => {
  if (event.data) pages = scan(event.data.files, event.data.query);
  const page = await pages.next();
  if (!page.done) self.postMessage(page.value);
};
