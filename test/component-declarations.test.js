import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parse } from '../src/compiler/language.js';
import {
  componentDeclarationEdit,
  readDeclarations,
} from '../src/compiler/component-declarations.js';

// The palette and the inspector only reach controls; these edits reach the component header the
// same way the inspector reaches a property — one splice against the live source at a time.
const run = (source, edit) => source.slice(0, edit.from) + edit.insert + source.slice(edit.to);
const apply = (source, args) => run(source, componentDeclarationEdit(source, args));
const looksLike = (source, pattern) => new RegExp(pattern).test(source);

const empty = 'component Demo {\n    Frame { width: 10; }\n}';
const states = 'component Demo {\n    state open: Bool = false;\n\n    Frame { width: 10; }\n}';
const tokens =
  'component Demo {\n    tokens {\n        colors.bg: #13110F;\n        sizes.row: 24;\n    }\n\n    Frame { width: 10; }\n}';

test('a state is added above the root control and reads back with its type and default', () => {
  const next = apply(empty, { kind: 'state', name: 'open', type: 'Bool', value: 'false' });
  assert.ok(looksLike(next, '    state open: Bool = false;\\n'));
  assert.equal(parse(next).stateDefinitions.open.type, 'Bool');
  assert.equal(parse(next).stateDefinitions.open.default, false);
});

test('an update keeps the type the file already spells when only the value arrives', () => {
  const next = apply(states, { kind: 'state', name: 'open', value: 'true' });
  assert.ok(next.includes('state open: Bool = true;'));
  assert.equal(parse(next).stateDefinitions.open.default, true);
});

test('a declared name is rewritten in place, not duplicated', () => {
  const next = apply(states, { kind: 'state', name: 'open', type: 'Bool', value: 'false' });
  assert.equal((next.match(/state open:/g) ?? []).length, 1);
});

test('a removed declaration takes its whole line and leaves no blank gap', () => {
  const next = apply(states, { kind: 'state', name: 'open', op: 'remove' });
  assert.ok(!next.includes('state open'));
  assert.ok(next.includes('    Frame { width: 10; }'));
  assert.equal(parse(next).stateDefinitions.open, undefined);
});

test('props cover required, optional and defaulted forms', () => {
  const required = apply(empty, { kind: 'prop', name: 'title', type: 'String', required: true });
  assert.ok(required.includes('required prop title: String;'));
  assert.equal(parse(required).propDefinitions.title.required, true);

  const optional = apply(empty, { kind: 'prop', name: 'subtitle', type: 'String?' });
  assert.ok(optional.includes('prop subtitle: String?;'));

  const defaulted = apply(empty, { kind: 'prop', name: 'tone', type: 'String', value: "'x'" });
  assert.ok(defaulted.includes("prop tone: String = 'x';"));
});

test('required can be turned off only where the compiler accepts it', () => {
  const source =
    'component Demo {\n    required prop title: String;\n\n    Frame { width: 10; }\n}';
  // A plain optional prop needs a default or a nullable type, so the update either carries one or
  // fails with that reason instead of a parser line number.
  assert.throws(
    () =>
      componentDeclarationEdit(source, {
        kind: 'prop',
        name: 'title',
        type: 'String',
        required: false,
      }),
    /String\?|значение по умолчанию/,
  );
  const defaulted = apply(source, {
    kind: 'prop',
    name: 'title',
    type: 'String',
    required: false,
    value: "''",
  });
  assert.ok(defaulted.includes("prop title: String = '';"));
  assert.equal(parse(defaulted).propDefinitions.title.required, false);
});

test('lets are added, updated and removed by name', () => {
  const added = apply(states, { kind: 'let', name: 'label', value: "'открыто'" });
  assert.ok(added.includes("let label = 'открыто';"));
  const updated = apply(added, { kind: 'let', name: 'label', value: "'закрыто'" });
  assert.ok(updated.includes("let label = 'закрыто';"));
  const removed = apply(updated, { kind: 'let', name: 'label', op: 'remove' });
  assert.ok(!removed.includes('let label'));
});

test('shortcuts are matched by their combo and rewritten in place', () => {
  const source =
    "component Demo {\n    state open: Bool = false;\n    shortcut 'Mod+J' -> state.toggle('open');\n\n    Frame { width: 10; }\n}";
  const updated = apply(source, {
    kind: 'shortcut',
    combo: 'Mod+J',
    action: "state.toggle('open')",
  });
  assert.equal((updated.match(/shortcut 'Mod\+J'/g) ?? []).length, 1);
  const added = apply(states, {
    kind: 'shortcut',
    combo: 'F3',
    action: "state.toggle('open')",
  });
  assert.ok(added.includes("shortcut 'F3' -> state.toggle('open');"));
  assert.equal(parse(added).shortcuts.at(-1).key, 'F3');
  const removed = apply(added, { kind: 'shortcut', combo: 'F3', op: 'remove' });
  assert.ok(!removed.includes("shortcut 'F3'"));
});

test('a token creates the tokens block when the component has none', () => {
  const next = apply(empty, { kind: 'token', name: 'colors.accent', value: '#3178BA' });
  assert.equal(
    next,
    empty.replace('    Frame', '    tokens {\n        colors.accent: #3178BA;\n    }\n    Frame'),
  );
  assert.ok(looksLike(next, 'tokens \\{\\n'));
  assert.deepEqual(parse(next).tokens['colors.accent'], { expr: '#3178BA' });
});

test('a header splice points at the declaration in both inline and multiline components', () => {
  for (const source of [empty, 'component Demo { Frame {} }']) {
    for (const [args, prefix] of [
      [{ kind: 'use', name: './Shared.ui' }, '#[use'],
      [{ kind: 'event', name: 'ready' }, 'event ready'],
      [{ kind: 'enum', name: 'Tone', value: 'A, B' }, 'enum Tone'],
      [{ kind: 'token', name: 'spacing.x', value: '8' }, 'spacing.x:'],
    ]) {
      const edit = componentDeclarationEdit(source, args);
      assert.ok(run(source, edit).startsWith(prefix, edit.start), prefix);
    }
  }
  const added = componentDeclarationEdit(tokens, { kind: 'token', name: 'spacing.y', value: '6' });
  assert.ok(run(tokens, added).startsWith('spacing.y:', added.start));
});

test('a token joins the existing block after its last entry', () => {
  const next = apply(tokens, { kind: 'token', name: 'colors.accent', value: '#3178BA' });
  assert.ok(looksLike(next, 'sizes\\.row: 24;\\n\\s+colors\\.accent: #3178BA;'));
  assert.deepEqual(parse(next).tokens['colors.accent'], { expr: '#3178BA' });
});

test('a token is updated and removed by its dotted name', () => {
  const updated = apply(tokens, { kind: 'token', name: 'sizes.row', value: '26' });
  assert.ok(updated.includes('sizes.row: 26;'));
  assert.equal(parse(updated).tokens['sizes.row'], 26);
  const removed = apply(tokens, { kind: 'token', name: 'sizes.row', op: 'remove' });
  assert.ok(!removed.includes('sizes.row'));
  assert.equal(parse(removed).tokens['sizes.row'], undefined);
});

test('an inline component still takes a declaration on its own line', () => {
  const next = apply('component Demo { Frame { width: 10; } }', {
    kind: 'state',
    name: 'open',
    type: 'Bool',
    value: 'true',
  });
  assert.ok(looksLike(next, '\\n {4}state open: Bool = true;\\n'));
  assert.equal(parse(next).stateDefinitions.open.default, true);
});

test('a declaration that is not found is reported instead of duplicated', () => {
  assert.throws(
    () => componentDeclarationEdit(states, { kind: 'state', name: 'missing', op: 'remove' }),
    /не найдено/,
  );
});

test('the type and value are required to create the declaration they belong to', () => {
  assert.throws(
    () => componentDeclarationEdit(empty, { kind: 'state', name: 'open', value: 'false' }),
    /нужен тип/,
  );
  assert.throws(
    () => componentDeclarationEdit(empty, { kind: 'state', name: 'open', type: 'Bool' }),
    /значение по умолчанию/,
  );
  assert.throws(
    () => componentDeclarationEdit(empty, { kind: 'prop', name: 'title' }),
    /нужен тип/,
  );
  assert.throws(
    () => componentDeclarationEdit(empty, { kind: 'shortcut', combo: 'F3' }),
    /действие/,
  );
});

test('a value the parser rejects is refused before the file changes', () => {
  assert.throws(
    () =>
      componentDeclarationEdit(empty, {
        kind: 'state',
        name: 'open',
        type: 'Bool',
        value: 'nope(',
      }),
    /не разобрано/,
  );
  assert.throws(
    () => componentDeclarationEdit(empty, { kind: 'token', name: 'sizes.row', value: '1 2 3;' }),
    /не разобрано/,
  );
});

test('a declaration shared with another statement is not cut out', () => {
  const shared = 'component Demo {\n    Frame { width: 10; } state open: Bool = false;\n}';
  assert.throws(
    () => componentDeclarationEdit(shared, { kind: 'state', name: 'open', op: 'remove' }),
    /не на отдельной строке/,
  );
});

test('unknown kinds, operations and names are refused', () => {
  assert.throws(() => componentDeclarationEdit(empty, { kind: 'window' }), /kind бывает/);
  assert.throws(
    () => componentDeclarationEdit(empty, { kind: 'state', name: 'open', op: 'rename' }),
    /op бывает/,
  );
  assert.throws(
    () =>
      componentDeclarationEdit(empty, {
        kind: 'state',
        name: 'bad-name',
        type: 'Bool',
        value: 'false',
      }),
    /Некорректное имя/,
  );
});

test('an event is added, rewritten and removed by name', () => {
  const added = apply(empty, { kind: 'event', name: 'save', value: 'value: String' });
  assert.ok(added.includes('event save(value: String);'));
  assert.deepEqual(parse(added).eventDefinitions.save, [{ name: 'value', type: 'String' }]);
  const rewritten = apply(added, { kind: 'event', name: 'save', value: '' });
  assert.ok(rewritten.includes('event save();'));
  const removed = apply(rewritten, { kind: 'event', name: 'save', op: 'remove' });
  assert.ok(!removed.includes('event save'));
});

test('an enum block keeps its variants one per line and is rewritten in place', () => {
  const added = apply(empty, { kind: 'enum', name: 'Tone', value: 'Accent, Danger' });
  assert.ok(/enum Tone \{\n\s+Accent,\n\s+Danger\n\s+\}/.test(added), added);
  assert.deepEqual(parse(added).enums.Tone, ['Accent', 'Danger']);
  const rewritten = apply(added, { kind: 'enum', name: 'Tone', value: 'Accent, Danger, Muted' });
  assert.deepEqual(parse(rewritten).enums.Tone, ['Accent', 'Danger', 'Muted']);
  assert.equal((rewritten.match(/enum Tone/g) ?? []).length, 1);
  const removed = apply(rewritten, { kind: 'enum', name: 'Tone', op: 'remove' });
  assert.ok(!removed.includes('enum Tone'));
});

test('a struct and a style are written as blocks with one entry per line', () => {
  const struct = apply(empty, { kind: 'struct', name: 'User', value: 'name: String; age: Int' });
  assert.ok(/struct User \{\n\s+name: String;\n\s+age: Int;\n\s+\}/.test(struct), struct);
  assert.deepEqual(parse(struct).structs.User, { name: 'String', age: 'Int' });
  const style = apply(empty, {
    kind: 'style',
    name: 'card',
    value: 'padding: 16; cornerRadius: 12',
  });
  assert.ok(/style card \{\n\s+padding: 16;\n\s+cornerRadius: 12;\n\s+\}/.test(style), style);
  assert.deepEqual(parse(style).styles.card, { padding: 16, cornerRadius: 12 });
});

test('localized dictionaries are added per locale and leave the others alone', () => {
  const ru = apply(empty, { kind: 'i18n', name: 'ru', value: "title: 'Входящие'" });
  assert.ok(ru.includes('i18n ru {'));
  assert.equal(parse(ru).i18n.ru.title, 'Входящие');
  const both = apply(ru, { kind: 'i18n', name: 'en', value: "title: 'Inbox'" });
  assert.equal(parse(both).i18n.ru.title, 'Входящие');
  assert.equal(parse(both).i18n.en.title, 'Inbox');
  const updated = apply(both, { kind: 'i18n', name: 'ru', value: "title: 'Входящие письма'" });
  assert.equal(parse(updated).i18n.ru.title, 'Входящие письма');
  assert.equal(parse(updated).i18n.en.title, 'Inbox');
  const removed = apply(updated, { kind: 'i18n', name: 'en', op: 'remove' });
  assert.ok(!removed.includes('i18n en'));
  assert.equal(parse(removed).i18n.ru.title, 'Входящие письма');
});

test('a localized dictionary edit leaves the rest of the header untouched', () => {
  const source = 'component Demo {\n    state open: Bool = false;\n\n    Frame { width: 10; }\n}';
  const next = apply(source, { kind: 'i18n', name: 'ru', value: "title: 'Привет'" });
  assert.ok(next.includes('state open: Bool = false;'));
  assert.equal((next.match(/state open/g) ?? []).length, 1);
});

test('block and event values are validated before the file changes', () => {
  assert.throws(
    () => componentDeclarationEdit(empty, { kind: 'enum', name: 'Tone', value: 'Accent, 1bad' }),
    /не имя/,
  );
  assert.throws(
    () => componentDeclarationEdit(empty, { kind: 'struct', name: 'User', value: 'nonsense' }),
    /имя: значение/,
  );
  assert.throws(
    () => componentDeclarationEdit(empty, { kind: 'style', name: 'card' }),
    /нужно содержимое/,
  );
  assert.throws(
    () =>
      componentDeclarationEdit(empty, { kind: 'event', name: 'save', value: 'bad(type: String)' }),
    Error,
  );
});

test('a declarations read lists every kind with the text it owns', () => {
  const source = `component Demo {
    enum Tone { Accent, Danger }
    struct User {
        name: String;
    }
    event opened(id: String);
    i18n ru { title: 'Входящие'; }
    style card {
        padding: 16;
    }
    tokens {
        colors.bg: #13110F;
    }
    required prop title: String;
    prop tone: Tone = Tone.Accent;
    state open: Bool = false;
    let label = 'x';
    shortcut 'Mod+J' -> state.toggle('open');

    Frame { width: 10; }
}`;
  const declarations = readDeclarations(source);
  assert.equal(declarations.component, 'Demo');
  assert.deepEqual(declarations.state, [
    { name: 'open', type: 'Bool', text: 'state open: Bool = false;' },
  ]);
  assert.deepEqual(
    declarations.prop.map(entry => entry.name),
    ['title', 'tone'],
  );
  assert.equal(declarations.prop[0].required, true);
  assert.deepEqual(declarations.event, [
    { name: 'opened', params: 'id: String', text: 'event opened(id: String);' },
  ]);
  assert.deepEqual(declarations.enum[0].variants, ['Accent', 'Danger']);
  assert.deepEqual(declarations.struct[0].fields, { name: 'String' });
  // A consumer can edit its own result without changing the next read of the same file.
  declarations.enum[0].variants.pop();
  declarations.struct[0].fields.name = 'Bool';
  const again = readDeclarations(source);
  assert.deepEqual(again.enum[0].variants, ['Accent', 'Danger']);
  assert.deepEqual(again.struct[0].fields, { name: 'String' });
  assert.equal(declarations.style[0].name, 'card');
  assert.deepEqual(
    declarations.i18n.map(entry => entry.name),
    ['ru'],
  );
  assert.deepEqual(declarations.token, [{ name: 'colors.bg', text: 'colors.bg: #13110F;' }]);
  assert.deepEqual(
    declarations.shortcut.map(entry => entry.combo),
    ['Mod+J'],
  );
  assert.equal(declarations.let[0].text, "let label = 'x';");
});

test('a token block inside a quoted value is not mistaken for the tokens block', () => {
  const tricky = `component Demo {
    prop note: String = 'tokens { fake: 1; }';

    Frame { width: 10; }
}`;
  const declarations = readDeclarations(tricky);
  assert.deepEqual(declarations.token, []);
  const next = apply(tricky, { kind: 'token', name: 'colors.bg', value: '#13110F' });
  assert.deepEqual(parse(next).tokens, { 'colors.bg': { expr: '#13110F' } });
  assert.equal((next.match(/prop note/g) ?? []).length, 1);
});

test('a block declaration lands on its own lines inside an inline component', () => {
  const inline = 'component Demo { Frame { width: 10; } }';
  const next = apply(inline, { kind: 'enum', name: 'Tone', value: 'Accent, Danger' });
  assert.ok(
    looksLike(next, 'component Demo \\{\\n {4}enum Tone \\{\\n {8}Accent,\\n {8}Danger\\n {4}\\}'),
  );
  assert.deepEqual(parse(next).enums.Tone, ['Accent', 'Danger']);
});

test('shared components are added, read back and removed as #[use] attributes', () => {
  const first = apply(empty, { kind: 'use', name: './theme.ui' });
  assert.ok(first.includes("#[use('./theme.ui')]\ncomponent Demo {"));
  assert.deepEqual(parse(first).uses, ['./theme.ui']);
  const second = apply(first, { kind: 'use', name: './extra.ui' });
  assert.deepEqual(parse(second).uses, ['./theme.ui', './extra.ui']);
  const removed = apply(second, { kind: 'use', name: './theme.ui', op: 'remove' });
  assert.deepEqual(parse(removed).uses, ['./extra.ui']);
  assert.throws(
    () => componentDeclarationEdit(removed, { kind: 'use', name: './missing.ui', op: 'remove' }),
    /не найдено/,
  );
});

test('the design attribute is one slot: a new path replaces the old one', () => {
  const linked = apply(empty, { kind: 'design', name: './Demo.design.ui' });
  assert.ok(linked.includes("#[design('./Demo.design.ui')]\ncomponent Demo {"));
  const replaced = apply(linked, { kind: 'design', name: './Other.design.ui' });
  assert.deepEqual(parse(replaced).designs, ['./Other.design.ui']);
  assert.equal((replaced.match(/#\[design/g) ?? []).length, 1);
  const removed = apply(replaced, { kind: 'design', name: './Other.design.ui', op: 'remove' });
  assert.deepEqual(parse(removed).designs, []);
});

test('the declarations read lists the attribute references with their text', () => {
  const source =
    "#[use('./theme.ui')]\n#[design('./Demo.design.ui')]\ncomponent Demo {\n    Frame { width: 10; }\n}";
  const declarations = readDeclarations(source);
  assert.deepEqual(declarations.use, [{ reference: './theme.ui', text: "#[use('./theme.ui')]" }]);
  assert.deepEqual(declarations.design, [
    { reference: './Demo.design.ui', text: "#[design('./Demo.design.ui')]" },
  ]);
});

test('a block that carries comments is not rewritten from arguments', () => {
  const source =
    'component Demo {\n    enum Tone {\n        // первый вариант\n        Accent\n    }\n\n    Frame { width: 10; }\n}';
  assert.throws(
    () => componentDeclarationEdit(source, { kind: 'enum', name: 'Tone', value: 'Accent, Danger' }),
    /комментарии/,
  );
});

test('a component keyword inside a string does not move the attribute insertion point', () => {
  const source = empty.replace(
    '    Frame',
    "    prop title: String = 'component Other {';\n    Frame",
  );
  assert.equal(
    apply(source, { kind: 'use', name: './theme.ui' }),
    "#[use('./theme.ui')]\n" + source,
  );
});

test('token ranges ignore commented entries', () => {
  const source = tokens.replace('sizes.row: 24;', '// sizes.fake: 99;\n        sizes.row: 24;');
  assert.deepEqual(
    readDeclarations(source).token.map(entry => entry.name),
    ['colors.bg', 'sizes.row'],
  );
});

test('events can share a line and allow whitespace before the semicolon', () => {
  const source = empty.replace('    Frame', '    event saved() ; event reset() ;\n    Frame');
  assert.deepEqual(
    readDeclarations(source).event.map(entry => [entry.name, entry.params]),
    [
      ['saved', ''],
      ['reset', ''],
    ],
  );
});

test('attributes on the same line retain both references', () => {
  const source = "#[use('./a.ui')] #[use('./b.ui')] " + empty;
  assert.deepEqual(
    readDeclarations(source).use.map(item => item.reference),
    ['./a.ui', './b.ui'],
  );
});
