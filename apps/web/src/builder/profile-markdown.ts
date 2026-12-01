import MarkdownIt from 'markdown-it';

// Keep player-authored prose self-contained, including in the preview.
const markdown = new MarkdownIt('commonmark', {html: false})
  .disable(['link', 'image', 'autolink', 'reference']);

export function renderBackstory(value: string) {
  return markdown.render(value);
}
