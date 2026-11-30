import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';
import { createContext, runInContext } from 'node:vm';

const source = await readFile(new URL('../assets/worklet.js', import.meta.url), 'utf8');

test('counts silent output quanta and reports a skipped render quantum', () => {
  const messages = [];
  let Processor;
  const runtime = createContext({
    AudioWorkletProcessor: class { port = { postMessage: (data) => messages.push(structuredClone(data)) }; },
    registerProcessor: (_name, implementation) => { Processor = implementation; },
    currentFrame: 0,
  });
  runInContext(source, runtime);
  const processor = new Processor();
  for (let quantum = 0; quantum < 30; quantum += 1) {
    runtime.currentFrame = (quantum + Number(quantum > 20)) * 128;
    const inputs = quantum === 10 ? [[]] : [ [new Float32Array(128).fill(0.1)] ];
    processor.process(inputs, [[new Float32Array(128)]]);
  }
  assert.equal(messages.length, 1);
  assert.equal(messages[0].blocks, 30);
  assert.deepEqual(messages[0].discontinuityFrames, [{ expected: 2688, actual: 2816 }]);
});
