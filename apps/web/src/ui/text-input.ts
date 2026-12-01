const whiteSpace = /\p{White_Space}/u;

export function validateTextInput(input: string, limit: number, allowControls = true) {
  // Rust str::trim uses Unicode White_Space. JavaScript trim also removes BOM and omits NEL.
  let start = 0;
  let end = input.length;
  while (start < end && whiteSpace.test(input[start])) start += 1;
  while (start < end && whiteSpace.test(input[end - 1])) end -= 1;
  const value = input.slice(start, end);
  let length = 0;
  for (const _ of value) {
    if (++length > limit) return { value, error: 'Il testo può contenere al massimo ' + limit + ' caratteri.' };
  }
  if (value.includes('\0') || (!allowControls && /\p{Cc}/u.test(value))) {
    return { value, error: 'Rimuovi i caratteri di controllo dal testo.' };
  }
  return { value, error: '' };
}
