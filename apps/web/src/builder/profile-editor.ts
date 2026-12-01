import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import { HighlightStyle, Language, defineLanguageFacet, languageDataProp, syntaxHighlighting } from '@codemirror/language';
import { Annotation, Compartment, EditorState, Transaction } from '@codemirror/state';
import { EditorView, keymap } from '@codemirror/view';
import { tags } from '@lezer/highlight';
import { parser } from '@lezer/markdown';
import { backstoryLimit } from './profile';
import { editBackstory, type BackstoryCommand } from './profile-markdown';

type Options = {
  parent: HTMLElement;
  value: string;
  disabled: boolean;
  inputId: string;
  headingId: string;
  onChange: (value: string) => void;
};

const externalChange = Annotation.define<boolean>();
const backstoryData = defineLanguageFacet();
const backstoryLanguage = new Language(backstoryData, parser.configure({
  props: [languageDataProp.add({ Document: backstoryData })],
  remove: ['HTMLBlock', 'HTMLTag', 'Link', 'Image', 'LinkReference'],
}), [], 'markdown');
const backstoryHighlighting = HighlightStyle.define([
  {tag: tags.heading, color: 'var(--gold)', fontWeight: '700'},
  {tag: tags.strong, fontWeight: '700'},
  {tag: tags.emphasis, fontStyle: 'italic'},
  {tag: [tags.processingInstruction, tags.quote, tags.monospace], color: 'var(--muted)'},
]);

export function createBackstoryEditor({parent, value, disabled, inputId, headingId, onChange}: Options) {
  const availability = new Compartment();
  const editing = (locked: boolean) => [EditorState.readOnly.of(locked), EditorView.editable.of(!locked)];
  const view = new EditorView({
    parent,
    doc: value,
    extensions: [
      availability.of(editing(disabled)),
      EditorView.contentAttributes.of({ id: inputId, 'aria-labelledby': headingId }),
      EditorView.lineWrapping,
      EditorView.theme({}, {dark: true}),
      history(),
      keymap.of([...defaultKeymap, ...historyKeymap]),
      backstoryLanguage,
      syntaxHighlighting(backstoryHighlighting),
      EditorState.changeFilter.of(({docChanged, newDoc, startState}) =>
        !docChanged || newDoc.length <= backstoryLimit || newDoc.length < startState.doc.length),
      EditorView.updateListener.of(({docChanged, state, transactions}) => {
        if (docChanged && !transactions.some(transaction => transaction.annotation(externalChange))) onChange(state.doc.toString());
      }),
    ],
  });

  function setValue(next: string) {
    const doc = view.state.toText(next);
    if (doc.eq(view.state.doc)) return;
    view.dispatch({
      changes: {from: 0, to: view.state.doc.length, insert: doc},
      annotations: [externalChange.of(true), Transaction.addToHistory.of(false)],
      filter: false,
    });
  }

  function setDisabled(locked: boolean) {
    if (locked !== view.state.readOnly) view.dispatch({effects: availability.reconfigure(editing(locked))});
  }

  function format(command: BackstoryCommand) {
    if (view.state.readOnly) return;
    const {from, to} = view.state.selection.main;
    const source = view.state.doc.toString();
    const next = editBackstory(source, from, to, command);
    if (next.value.length > backstoryLimit) return;

    const firstLine = view.state.doc.lineAt(from).from;
    const start = command === 'heading' || command === 'list' ? firstLine : from;
    const end = to + next.value.length - source.length;
    view.dispatch({
      changes: {from: start, to, insert: next.value.slice(start, end)},
      selection: {anchor: next.start, head: next.end},
      userEvent: 'input.format',
      scrollIntoView: true,
    });
    view.focus();
  }

  return {view, setValue, setDisabled, format};
}
