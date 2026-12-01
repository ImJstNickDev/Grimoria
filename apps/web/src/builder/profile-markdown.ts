import MarkdownIt from 'markdown-it';

// Keep player-authored prose self-contained, including in the preview.
const markdown = new MarkdownIt('commonmark', {html: false})
  .disable(['link', 'image', 'autolink', 'reference']);

export function renderBackstory(value: string) {
  return markdown.render(value);
}

export type BackstoryCommand = 'heading' | 'strong' | 'emphasis' | 'list';

export function editBackstory(value: string, start: number, end: number, command: BackstoryCommand) {
  if (command === 'strong' || command === 'emphasis') {
    const marker = command === 'strong' ? '**' : '*';
    return {
      value: value.slice(0, start) + marker + value.slice(start, end) + marker + value.slice(end),
      start: start + marker.length,
      end: end + marker.length,
    };
  }

  const prefix = command === 'heading' ? '## ' : '- ';
  const firstLine = start === 0 ? 0 : value.lastIndexOf('\n', start - 1) + 1;
  let updated = value.slice(0, firstLine) + prefix + value.slice(firstLine, end);
  let extra = prefix.length;
  if (command === 'list') {
    const selection = value.slice(firstLine, end).replace(/\n(?!\n|$)/gu, () => {
      extra += prefix.length;
      return '\n' + prefix;
    });
    updated = value.slice(0, firstLine) + prefix + selection;
  }
  return {value: updated + value.slice(end), start: start + prefix.length, end: end + extra};
}
