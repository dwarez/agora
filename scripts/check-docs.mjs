import assert from 'node:assert/strict';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

// Only reviewed guides and assets belong in a downloadable preview.
const files = [
  'LICENSE', 'README.md', 'SECURITY.md', 'CONTRIBUTING.md', 'adapters/omp/README.md',
  'docs/README.md', 'docs/START.md', 'docs/WORKFLOWS.md', 'docs/INTEGRATIONS.md',
  'docs/REMOTE.md', 'docs/CLI.md', 'docs/ARCHIVE.md', 'docs/BUDGET.md',
  'docs/STATUS.md', 'docs/ROADMAP.md', 'docs/images/inbox.png', 'docs/images/knowledge.png',
];

export function offlineGuides(root) {
  const headings = new Map();
  const links = [];
  for (const file of readdirSync(join(root, 'docs'), {recursive:true})) {
    if (file.endsWith('.md')) assert(files.includes(`docs/${file}`), `Review and package docs/${file}`);
  }
  for (const file of files) {
    const path = join(root, file);
    assert(statSync(path).size, `Empty file: ${file}`);
    if (!file.endsWith('.md')) continue;
    const anchors = new Set();
    headings.set(file, anchors);
    let fenced = false;
    const lines = readFileSync(path, 'utf8').split('\n');
    for (const [index, line] of lines.entries()) {
      if (/^\s*```/.test(line)) fenced = !fenced;
      if (fenced) continue;
      const heading = /^#{1,6} +(.+)/.exec(line);
      if (heading) anchors.add(heading[1].trim().toLowerCase().replace(/[^\p{L}\p{N}_ -]/gu, '').replaceAll(' ', '-'));
      for (const [, href] of line.matchAll(/\]\(([^)\s]+)\)/g)) {
        if (/^(https?:|mailto:)/.test(href)) continue;
        const [name, anchor] = decodeURIComponent(href).split('#');
        const target = name ? relative(root, resolve(dirname(path), name)) : file;
        links.push({target, anchor, source:`${file}:${index + 1} → ${href}`});
      }
    }
    assert(!fenced, `Unclosed code block in ${file}`);
  }
  for (const {target, anchor, source} of links) {
    assert(files.includes(target), `Missing offline destination: ${source}`);
    if (anchor) assert(headings.get(target)?.has(anchor), `Unknown heading: ${source}`);
  }
  for (const file of headings.keys()) {
    if (file.startsWith('docs/') && file !== 'docs/README.md') {
      assert(links.some(link => link.source.startsWith('docs/README.md:') && link.target === file), `Add ${file} to the guide index`);
    }
  }
  console.log(`Checked ${headings.size} guides and ${links.length} local references`);
  return files;
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) offlineGuides(resolve(process.argv[2] ?? '.'));
