// @ts-check
// The header of a component — local state, props, lets, shortcuts, tokens, events, enums, structs,
// styles and i18n dictionaries — had no MCP command: the palette and inspector edit controls, and
// `component_property` only reaches a control's property, so an agent that needed `state` or
// `shortcut` had to rewrite the whole file. Each edit here splices exactly one declaration the way
// the inspector splices one property, and the result is parsed and read back before it commits, so a
// stray brace or a stale offset cannot slip through.
import { equalValues } from './expressions.js';
import { parseShared } from './language.js';
import { blockAnchor, lineSpan, lineStartOf, propertyName, probeValue } from './property-edit.js';

const stale = 'Исходник изменился: перечитайте файл';

// Kinds whose value is a single statement line; `state`/`prop`/`let` parse into `defaultRanges`,
// and a shortcut carries its own range, so those need no text scan.
export const DECLARATION_KINDS = [
  'state',
  'prop',
  'let',
  'shortcut',
  'token',
  'event',
  'enum',
  'struct',
  'style',
  'i18n',
  'use',
  'design',
];
export const BLOCK_KINDS = ['enum', 'struct', 'style', 'i18n'];
// The only two attributes the language declares: shared components to import and the design file
// the states panel authors. They sit above the component keyword, not in its header.
export const ATTRIBUTE_KINDS = ['use', 'design'];
const OPS = ['upsert', 'remove'];
const GROUPS = {
  state: 'states',
  prop: 'props',
  let: 'lets',
  shortcut: 'shortcuts',
  token: 'tokens',
  event: 'events',
  enum: 'enums',
  struct: 'structs',
  style: 'styles',
};
const labelOf = (kind, key) => `${kind} ${key}`;

// Forma strings are single-quoted and may escape the quote; a declaration value can hold braces, so
// every block scan skips them instead of counting their braces as structure.
function stringEnd(source, at) {
  for (let i = at + 1; i < source.length; i++) {
    if (source[i] === '\\') i++;
    else if (source[i] === "'") return i;
  }
  return source.length;
}
function matchBrace(source, open) {
  let depth = 0;
  for (let i = open; i < source.length; i++) {
    const char = source[i];
    if (char === "'") {
      i = stringEnd(source, i);
      continue;
    }
    if (char === '/' && source[i + 1] === '/') {
      i = source.indexOf('\n', i);
      if (i < 0) return -1;
      continue;
    }
    if (char === '/' && source[i + 1] === '*') {
      i = source.indexOf('*/', i + 2);
      if (i < 0) return -1;
      i++;
      continue;
    }
    if (char === '{') depth++;
    else if (char === '}' && --depth === 0) return i;
  }
  return -1;
}
// Keyword scans read text, not meaning: comments and quoted values are blanked out at the same
// length so a `style x {` inside a string or a commented-out block cannot be mistaken for a
// declaration, while every offset still points into the original source.
function maskNonCode(source) {
  const out = source.split('');
  for (let i = 0; i < source.length; i++) {
    const char = source[i];
    if (char === "'") {
      const close = stringEnd(source, i);
      for (let j = i + 1; j < close; j++) if (out[j] !== '\n') out[j] = ' ';
      i = close;
    } else if (char === '/' && source[i + 1] === '/') {
      const end = source.indexOf('\n', i);
      const stop = end < 0 ? source.length : end;
      for (let j = i; j < stop; j++) out[j] = ' ';
      i = stop - 1;
    } else if (char === '/' && source[i + 1] === '*') {
      const end = source.indexOf('*/', i + 2);
      const stop = end < 0 ? source.length : end + 2;
      for (let j = i; j < stop; j++) if (out[j] !== '\n') out[j] = ' ';
      i = stop - 1;
    }
  }
  return out.join('');
}
const maskedHeader = (source, doc) => maskNonCode(source.slice(0, doc.nodes?.[0]?.start));
// The body of the component: the parser reports the root control, not the component header, so the
// opening brace is found from the keyword text that precedes it.
function componentHeader(source) {
  const keyword = /\bcomponent\s+[A-Za-z_]\w*/;
  const match = keyword.exec(source);
  if (!match) throw Error('Файл не является компонентом');
  const open = source.indexOf('{', match.index + match[0].length);
  if (open < 0) throw Error('У компонента не найдено тело');
  return { start: match.index, open };
}
// `#[use('./theme.ui')]` and `#[design('./Name.design.ui')]` are statements of their own above the
// component keyword; the parser keeps only the references (`uses`, `designs`), so the lines are read
// from the text to keep their ranges.
function attributeStatements(source, header) {
  const { start } = componentHeader(header);
  // The scan runs on masked text so a commented-out attribute cannot match, but masking blanks the
  // quoted value: the reference itself is read back from the real line between its quotes.
  const masked = header.slice(0, start);
  const finder = /#\[\s*(use|design)\s*\(\s*'[^']*'\s*\)\s*\]/g;
  const statements = [];
  for (let found; (found = finder.exec(masked));) {
    const from = found.index;
    const to = found.index + found[0].length;
    const text = source.slice(from, to);
    const open = text.indexOf("'");
    const close = text.lastIndexOf("'");
    statements.push({
      attribute: found[1],
      reference: open >= 0 && close > open ? text.slice(open + 1, close) : '',
      from,
      to,
    });
  }
  return statements;
}
// A comment inside a block cannot survive a rewrite: the entries are rebuilt from the arguments, so
// an update would silently drop it. Detecting one keeps the source honest instead.
function hasComment(text) {
  for (let i = 0; i < text.length; i++) {
    const char = text[i];
    if (char === "'") {
      i = stringEnd(text, i);
      continue;
    }
    if (char === '/' && (text[i + 1] === '/' || text[i + 1] === '*')) return true;
  }
  return false;
}
// `tokens` entries live between braces, so they are read from the text rather than from the parsed
// map, which keeps their ranges.
function tokensBlock(source, masked) {
  // The keyword is searched in code only: a `prop text: String = 'tokens { ... }';` above the root
  // would otherwise hand back the braces of a quoted value as if they were the token block.
  const keyword = /\btokens\s*\{/g;
  let match = null;
  for (let found; (found = keyword.exec(masked));) match = found;
  if (!match) return null;
  const open = match.index + match[0].length - 1;
  const close = matchBrace(source, open);
  if (close < 0) throw Error('Блок tokens не закрыт');
  const body = masked.slice(open + 1, close);
  const entries = [];
  const entry = /(\w+(?:\.\w+)*)\s*:[^;]*;/g;
  for (let found; (found = entry.exec(body));) {
    const from = open + 1 + found.index;
    entries.push({ name: found[1], from, to: from + found[0].length });
  }
  return { open, close, entries };
}
// Match the terminator on masked text so comments cannot close the event early.
function eventStatements(source, masked) {
  const finder = /\bevent\s+([A-Za-z_]\w*)\s*\([^;]*\)\s*;/g;
  const statements = [];
  for (let found; (found = finder.exec(masked));) {
    const from = found.index;
    const params = source
      .slice(from + found[0].indexOf('(') + 1, from + found[0].lastIndexOf(')'))
      .trim();
    statements.push({ name: found[1], from, to: finder.lastIndex, params });
  }
  return statements;
}
// Enum/struct/style/i18n blocks: keyword, name and the paired braces give the whole declaration, and
// the brace scan keeps inner braces (they are not expected today) from ending it early.
function declarationBlocks(source, masked) {
  const finder = /\b(enum|struct|style|i18n)\s+([A-Za-z_]\w*)\s*\{/g;
  const blocks = [];
  for (let found; (found = finder.exec(masked));) {
    const open = masked.indexOf('{', found.index + found[0].length - 1);
    if (open < 0) continue;
    const close = matchBrace(source, open);
    if (close < 0) throw Error(`Блок ${found[1]} ${found[2]} не закрыт`);
    blocks.push({ kind: found[1], name: found[2], from: found.index, open, close, to: close + 1 });
    finder.lastIndex = close + 1;
  }
  return blocks;
}
// Every declaration kind as it reads back from the parser: the safety check compares this shape, so
// an edit that silently changed a neighbour is refused instead of committed. Localized dictionaries
// stay out of it — one locale changes many flattened keys — and are checked on their own below.
function readingOf(doc) {
  return {
    states: doc.stateDefinitions ?? {},
    props: doc.propDefinitions ?? {},
    lets: doc.lets ?? {},
    tokens: doc.tokens ?? {},
    shortcuts: (doc.shortcuts ?? []).map(shortcut => [
      shortcut.key,
      shortcut.action,
      shortcut.args ?? [],
    ]),
    events: doc.eventDefinitions ?? {},
    enums: doc.enums ?? {},
    structs: doc.structs ?? {},
    styles: doc.styles ?? {},
    uses: doc.uses ?? [],
    designs: doc.designs ?? [],
  };
}
function probe(text, what) {
  try {
    return probeValue(text);
  } catch (error) {
    throw Error(`${what} не разобрано: ${error.message}`);
  }
}
// A declaration already in the file: its name and the exact text it owns, which an update keeps for
// the parts the caller did not spell out.
function findDeclaration(source, doc, spec, mode = 'upsert') {
  if (ATTRIBUTE_KINDS.includes(spec.kind)) {
    const statements = attributeStatements(source, maskedHeader(source, doc));
    const same = statements.find(
      item => item.attribute === spec.kind && item.reference === spec.name,
    );
    if (same) return { name: spec.name, from: same.from, to: same.to, attribute: spec.kind };
    // One component has one design file, so setting a new path replaces the existing attribute.
    if (spec.kind === 'design' && mode === 'upsert') {
      const linked = statements.find(item => item.attribute === 'design');
      if (linked) return { name: spec.name, from: linked.from, to: linked.to, attribute: 'design' };
    }
    return null;
  }
  if (spec.kind === 'token') {
    const block = tokensBlock(source, maskedHeader(source, doc));
    const entry = block?.entries.find(item => item.name === spec.name);
    return entry ? { name: entry.name, from: entry.from, to: entry.to } : null;
  }
  if (spec.kind === 'shortcut') {
    const shortcut = (doc.shortcuts ?? []).find(item => item.key === spec.combo);
    return shortcut ? { name: spec.combo, from: shortcut.from, to: shortcut.to } : null;
  }
  if (spec.kind === 'event') {
    const statement = eventStatements(source, maskedHeader(source, doc)).find(
      item => item.name === spec.name,
    );
    return statement ?? null;
  }
  if (BLOCK_KINDS.includes(spec.kind)) {
    const block = declarationBlocks(source, maskedHeader(source, doc)).find(
      item => item.kind === spec.kind && item.name === spec.name,
    );
    return block ? { name: block.name, from: block.from, to: block.to, block } : null;
  }
  const names =
    spec.kind === 'state'
      ? doc.stateDefinitions
      : spec.kind === 'prop'
        ? doc.propDefinitions
        : doc.lets;
  if (!names || !Object.hasOwn(names, spec.name)) return null;
  const range = doc.defaultRanges?.[spec.name];
  if (!range) throw Error(`Строка объявления ${spec.name} не определена: правьте исходник`);
  return { name: spec.name, from: range.from, to: range.to };
}
// Split a value list on a separator outside strings and bracket groups: style values may contain
// commas, enum variants never contain a semicolon, and so on.
function splitEntries(text, separator) {
  const entries = [];
  let start = 0;
  let depth = 0;
  for (let i = 0; i < text.length; i++) {
    const char = text[i];
    if (char === "'") {
      i = stringEnd(text, i);
      continue;
    }
    if ('([{'.includes(char)) depth++;
    else if (')]}'.includes(char)) depth--;
    else if (char === separator && depth <= 0) {
      entries.push(text.slice(start, i).trim());
      start = i + 1;
    }
  }
  entries.push(text.slice(start).trim());
  return entries.filter(Boolean);
}
// The statement text as the file spells it, so an update that only turns a flag on keeps its type
// and default instead of demanding them again.
function statementText(source, doc, spec, existing) {
  const value = (spec.value ?? '').trim();
  const type = (spec.type ?? '').trim();
  const previous = existing ? source.slice(existing.from, existing.to) : '';
  const defaultText = () => {
    const equals = previous.indexOf('=');
    return equals < 0
      ? ''
      : previous
          .slice(equals + 1)
          .replace(/;\s*$/, '')
          .trim();
  };
  if (spec.kind === 'state') {
    const stateType = type || doc.stateDefinitions?.[spec.name]?.type || '';
    if (!stateType) throw Error('Состоянию нужен тип: Bool, Int, String или List<String>');
    const stateValue = value || defaultText();
    if (!stateValue) throw Error('Состоянию нужно значение по умолчанию, например false или 0');
    probe(stateValue, 'Значение по умолчанию');
    return `state ${spec.name}: ${stateType} = ${stateValue};`;
  }
  if (spec.kind === 'prop') {
    const propType = type || doc.propDefinitions?.[spec.name]?.type || '';
    if (!propType) throw Error('Свойству нужен тип: String, Bool, Int или String?');
    const required =
      spec.required === true ||
      (spec.required === undefined &&
        (doc.propDefinitions?.[spec.name]?.required === true ||
          /^\s*required\s+prop\b/.test(previous)));
    const propValue = value || defaultText();
    if (propValue) probe(propValue, 'Значение по умолчанию');
    // The compiler refuses a plain optional prop with no default, so the reason is reported here
    // instead of coming back as a line number from the parser.
    if (!required && !propValue && !propType.endsWith('?'))
      throw Error('Необязательному свойству нужен тип вида String? или значение по умолчанию');
    // A nullable prop without a value keeps the `?` the type already carries: writing `= null`
    // would turn an optional property into one with an explicit default.
    const suffix = propValue ? ` = ${propValue}` : '';
    return `${required ? 'required prop' : 'prop'} ${spec.name}: ${propType}${suffix};`;
  }
  if (spec.kind === 'let') {
    const expression = value || defaultText();
    if (!expression) throw Error('Вычисляемому let нужно выражение, например count * 2');
    probe(expression, 'Выражение let');
    return `let ${spec.name} = ${expression};`;
  }
  if (spec.kind === 'shortcut') {
    const action = (spec.action ?? '').trim().replace(/;\s*$/, '');
    if (!action) throw Error("Шорткату нужно действие, например state.toggle('expanded')");
    return `shortcut '${spec.combo}' -> ${action};`;
  }
  if (spec.kind === 'event') {
    const params = (spec.value ?? '').trim().replace(/;\s*$/, '');
    return `event ${spec.name}(${params});`;
  }
  if (ATTRIBUTE_KINDS.includes(spec.kind)) {
    if (!spec.name || /['\n]/.test(spec.name))
      throw Error("Укажите путь в name, например './theme.ui'");
    return `#[${spec.kind}('${spec.name}')]`;
  }
  if (!value) throw Error('Токену нужно значение, например #13110F или 24');
  probe(value, 'Значение токена');
  return `${spec.name}: ${value};`;
}
// A block declaration keeps one entry per line, so the value argument is a list of entries in the
// file's own spelling: variants for an enum, `name: Type` fields for a struct, `property: value`
// pairs for a style, `key: 'text'` lines for a locale.
function blockEntries(kind, value) {
  const text = value.trim();
  if (!text) {
    const sample = {
      enum: 'Accent, Danger',
      struct: 'name: String; age: Int',
      style: 'padding: 16; cornerRadius: 12',
      i18n: "title: 'Входящие'",
    }[kind];
    throw Error(`Блоку ${kind} нужно содержимое, например: ${sample}`);
  }
  const entries = splitEntries(text, kind === 'enum' ? ',' : ';');
  if (!entries.length) throw Error(`Блоку ${kind} нужно содержимое`);
  if (kind === 'enum') {
    for (const entry of entries)
      if (!propertyName.test(entry)) throw Error(`Вариант enum ${entry} — не имя`);
  } else {
    for (const entry of entries)
      if (!/^[^:]+:\s*\S/.test(entry)) throw Error(`Строка «${entry}» не в виде «имя: значение»`);
  }
  return entries;
}
function blockText(kind, name, entries, indent) {
  const head = kind === 'i18n' ? `i18n ${name}` : `${kind} ${name}`;
  const lines = entries.map(entry =>
    kind === 'enum'
      ? `${indent}    ${entry},`
      : `${indent}    ${entry}${entry.endsWith(';') ? '' : ';'}`,
  );
  if (kind === 'enum') {
    lines[lines.length - 1] = lines[lines.length - 1].replace(/,$/, '');
  }
  return `${head} {\n${lines.join('\n')}\n${indent}}`;
}
function indentAt(source, at) {
  const line = lineStartOf(source, at);
  return source.slice(line, at);
}
// A new declaration goes right above the root control: the parser reads declarations before nodes,
// and everything already declared sits there too, so the new line joins its own group.
function declarationAnchor(source, doc) {
  const node = doc.nodes?.[0];
  if (!node) throw Error('У компонента нет корневого контрола: объявление некуда поставить');
  const nodeLine = lineStartOf(source, node.start);
  const indent = source.slice(nodeLine, node.start);
  if (/^[ \t]*$/.test(indent)) return { from: nodeLine, indent, inline: false };
  return {
    from: componentHeader(maskedHeader(source, doc)).open + 1,
    indent: '    ',
    inline: true,
  };
}
// Attributes go above the component keyword, after the ones already there.
function attributeAnchor(source, doc) {
  const { start } = componentHeader(maskedHeader(source, doc));
  const lineStart = lineStartOf(source, start);
  const indent = source.slice(lineStart, start);
  if (!/^[ \t]*$/.test(indent)) return { from: start, indent: '', inline: true };
  return { from: lineStart, indent, inline: false };
}
function removalSpan(source, existing) {
  const { lineStart, lineEnd, cutFrom, cutTo } = lineSpan(source, existing.from, existing.to);
  const prefix = source.slice(lineStart, existing.from);
  const suffix = source.slice(existing.to, lineEnd);
  if (!/^[ \t]*$/.test(prefix) || !/^\s*(?:(?:\/\/[^\n]*|\/\*[\s\S]*?\*\/)\s*)*$/.test(suffix))
    throw Error('Объявление не на отдельной строке: правьте исходник');
  return { cutFrom, cutTo };
}
// The statement has to be the only change: the file reads as the old one with this declaration
// added, replaced or dropped, and nothing else.
function verifyReading(doc, nextDoc, spec, mode) {
  const expected = structuredClone(readingOf(doc));
  const after = readingOf(nextDoc);
  if (ATTRIBUTE_KINDS.includes(spec.kind)) {
    const list = spec.kind === 'use' ? 'uses' : 'designs';
    if (mode === 'remove') expected[list] = expected[list].filter(item => item !== spec.name);
    else if (spec.kind === 'design') expected[list] = [spec.name];
    else if (!expected[list].includes(spec.name)) expected[list].push(spec.name);
    if (JSON.stringify(after) !== JSON.stringify(expected))
      throw Error(`${stale} (соседние объявления изменились)`);
    return;
  }
  const group = GROUPS[spec.kind];
  // A localized dictionary is checked by verifyI18n; here every other group still has to read back
  // exactly as before.
  if (!group) {
    if (JSON.stringify(after) !== JSON.stringify(expected))
      throw Error(`${stale} (изменились соседние объявления)`);
    return;
  }
  const key = spec.kind === 'shortcut' ? spec.combo : spec.name;
  if (group === 'shortcuts') {
    if (mode === 'remove') expected.shortcuts = expected.shortcuts.filter(item => item[0] !== key);
    else {
      const found = after.shortcuts.find(item => item[0] === key);
      if (!found) throw Error(`${stale} (шорткат не появился)`);
      const index = expected.shortcuts.findIndex(item => item[0] === key);
      if (index < 0) expected.shortcuts.push(found);
      else expected.shortcuts[index] = found;
    }
  } else if (mode === 'remove') {
    delete expected[group][key];
  } else {
    if (!Object.hasOwn(after[group], key)) throw Error(`${stale} (объявление не появилось)`);
    expected[group][key] = after[group][key];
  }
  if (JSON.stringify(after) !== JSON.stringify(expected))
    throw Error(`${stale} (изменились соседние объявления)`);
}
// Localized dictionaries flatten into the base keys of every other locale, so the edit is checked on
// its own: no other locale may change, and the edited one reads back as a dictionary.
function verifyI18n(doc, nextDoc, locale, mode) {
  const before = doc.i18n ?? {};
  const after = nextDoc.i18n ?? {};
  const locales = value =>
    Object.keys(value).filter(
      key => !key.includes('.') && value[key] && typeof value[key] === 'object',
    );
  for (const other of locales(before)) {
    if (other === locale) continue;
    if (JSON.stringify(before[other]) !== JSON.stringify(after[other]))
      throw Error(`${stale} (изменился словарь ${other})`);
  }
  if (mode === 'remove') {
    if (Object.hasOwn(after, locale)) throw Error(`${stale} (словарь ${locale} не удалился)`);
    return;
  }
  if (!after[locale] || typeof after[locale] !== 'object')
    throw Error(`${stale} (словарь ${locale} не прочитался)`);
}
// The editor itself would show a broken header; an agent gets the reason instead.
function assertReadBack(nextDoc, spec) {
  const value = (spec.value ?? '').trim();
  const type = (spec.type ?? '').trim();
  if (spec.kind === 'state') {
    const state = nextDoc.stateDefinitions?.[spec.name];
    if (!state) throw Error(`Состояние ${spec.name} не прочиталось обратно`);
    if (type && state.type !== type) throw Error(`Тип разобрался как ${state.type}`);
    if (value && !equalValues(state.default, probe(value, 'Значение по умолчанию')))
      throw Error('Значение по умолчанию разобралось иначе, чем в аргументе');
    return;
  }
  if (spec.kind === 'prop') {
    const prop = nextDoc.propDefinitions?.[spec.name];
    if (!prop) throw Error(`Свойство ${spec.name} не прочиталось обратно`);
    if (type && prop.type !== type) throw Error(`Тип разобрался как ${prop.type}`);
    if (spec.required !== undefined && prop.required !== spec.required)
      throw Error('required разобрался иначе, чем в аргументе');
    if (value) probe(value, 'Значение по умолчанию');
    return;
  }
  if (spec.kind === 'let') {
    if (!Object.hasOwn(nextDoc.lets ?? {}, spec.name))
      throw Error(`let ${spec.name} не прочитался обратно`);
    if (value && !equalValues(nextDoc.lets[spec.name], probe(value, 'Выражение let')))
      throw Error('Выражение разобралось иначе, чем в аргументе');
    return;
  }
  if (spec.kind === 'shortcut') {
    if (!(nextDoc.shortcuts ?? []).some(item => item.key === spec.combo))
      throw Error(`Шорткат ${spec.combo} не прочитался обратно`);
    return;
  }
  if (ATTRIBUTE_KINDS.includes(spec.kind)) {
    const list = spec.kind === 'use' ? nextDoc.uses : nextDoc.designs;
    if (!(list ?? []).includes(spec.name))
      throw Error(`Объявление ${spec.kind} ${spec.name} не прочиталось обратно`);
    return;
  }
  if (spec.kind === 'event') {
    if (!Object.hasOwn(nextDoc.eventDefinitions ?? {}, spec.name))
      throw Error(`Событие ${spec.name} не прочиталось обратно`);
    return;
  }
  if (spec.kind === 'enum') {
    const variants = nextDoc.enums?.[spec.name];
    if (!variants) throw Error(`Enum ${spec.name} не прочитался обратно`);
    const expected = blockEntries('enum', value).map(entry =>
      entry.includes('.') ? entry.slice(entry.lastIndexOf('.') + 1) : entry,
    );
    if (JSON.stringify(variants) !== JSON.stringify(expected))
      throw Error(`Варианты разобрались как ${variants.join(', ')}`);
    return;
  }
  if (spec.kind === 'struct') {
    if (!nextDoc.structs?.[spec.name]) throw Error(`Struct ${spec.name} не прочитался обратно`);
    return;
  }
  if (spec.kind === 'style') {
    if (!nextDoc.styles?.[spec.name]) throw Error(`Style ${spec.name} не прочитался обратно`);
    return;
  }
  if (spec.kind === 'i18n') {
    if (!nextDoc.i18n?.[spec.name]) throw Error(`Словарь ${spec.name} не прочитался обратно`);
    return;
  }
  if (!Object.hasOwn(nextDoc.tokens ?? {}, spec.name))
    throw Error(`Токен ${spec.name} не прочитался обратно`);
}
const rangeText = (source, range) => source.slice(range.from, range.to).trim();

/**
 * One declaration edit over the live source: an upsert returns the splice that creates or rewrites
 * the named declaration, a remove the splice that drops the line it owns. The caller commits
 * `{from, to, insert}` and can point the designer at `start`.
 * @param {string} source
 * @param {{ kind?: string, op?: string, name?: string, combo?: string, action?: string,
 *   type?: string, value?: string, required?: boolean }} args
 */
export function componentDeclarationEdit(source, args = {}) {
  const kind = String(args.kind ?? '').trim();
  if (!DECLARATION_KINDS.includes(kind)) throw Error(`kind бывает ${DECLARATION_KINDS.join(', ')}`);
  const op = String(args.op ?? 'upsert').trim();
  if (!OPS.includes(op)) throw Error('op бывает upsert или remove');
  const spec = {
    kind,
    name: kind === 'shortcut' ? '' : String(args.name ?? '').trim(),
    combo: String(args.combo ?? '').trim(),
    action: String(args.action ?? '').trim(),
    type: String(args.type ?? '').trim(),
    value: String(args.value ?? '').trim(),
    required: typeof args.required === 'boolean' ? args.required : undefined,
  };
  if (kind === 'shortcut') {
    if (!spec.combo) throw Error("Укажите клавиши (combo), например 'Mod+K'");
    if (op === 'upsert' && !spec.action)
      throw Error("Укажите действие (action), например state.toggle('x')");
  } else if (ATTRIBUTE_KINDS.includes(kind)) {
    if (!spec.name) throw Error("Укажите путь в name, например './theme.ui'");
  } else {
    if (!spec.name) throw Error('Укажите name объявления');
    if (!propertyName.test(spec.name)) throw Error(`Некорректное имя ${spec.name}`);
  }
  const doc = parseShared(source);
  const existing = findDeclaration(source, doc, spec, op);
  const key = kind === 'shortcut' ? spec.combo : spec.name;
  // Check the same invariants on every route, including attributes and block removals.
  function checked(from, to, insert, start = from) {
    const nextDoc = parseShared(source.slice(0, from) + insert + source.slice(to));
    if (kind === 'i18n') verifyI18n(doc, nextDoc, spec.name, op);
    verifyReading(doc, nextDoc, spec, op);
    if (op === 'upsert') assertReadBack(nextDoc, spec);
    return { from, to, insert, start };
  }

  if (op === 'remove') {
    if (!existing) throw Error(`Объявление ${labelOf(kind, key)} не найдено`);
    const { cutFrom, cutTo } = removalSpan(source, existing);
    return checked(cutFrom, cutTo, '');
  }

  if (BLOCK_KINDS.includes(kind)) {
    const entries = blockEntries(kind, spec.value);
    if (existing) {
      if (!('block' in existing) || !existing.block) throw Error(stale);
      const inner = source.slice(existing.block.open + 1, existing.block.close);
      if (hasComment(inner))
        throw Error(`В блоке ${kind} ${spec.name} есть комментарии: правьте исходник`);
      const text = blockText(kind, spec.name, entries, indentAt(source, existing.from));
      return checked(existing.from, existing.to, text);
    }
    const { from, indent, inline } = declarationAnchor(source, doc);
    const text = blockText(kind, spec.name, entries, indent);
    const prefix = inline ? `\n${indent}` : indent;
    return checked(from, from, prefix + text + (inline ? '\n' : '\n\n'), from + prefix.length);
  }

  const statement = statementText(source, doc, spec, existing);
  if (existing) return checked(existing.from, existing.to, statement);

  if (ATTRIBUTE_KINDS.includes(kind)) {
    const { from, indent, inline } = attributeAnchor(source, doc);
    const insert = inline ? `${statement} ` : `${indent}${statement}\n`;
    return checked(from, from, insert, from + indent.length);
  }

  if (kind === 'token') {
    const block = tokensBlock(source, maskedHeader(source, doc));
    if (block) {
      const { from, to, text, tail } = blockAnchor(source, {
        start: block.open,
        end: block.close + 1,
        items: block.entries,
      });
      return checked(from, to, text + statement + tail, from + text.length);
    }
  }

  const { from, indent, inline } = declarationAnchor(source, doc);
  const prefix = inline ? `\n${indent}` : indent;
  if (kind === 'token') {
    const head = `${prefix}tokens {\n${indent}    `;
    return checked(from, from, `${head}${statement}\n${indent}}\n`, from + head.length);
  }
  return checked(from, from, prefix + statement + '\n', from + prefix.length);
}

/**
 * Every declaration of the component with the text it owns, so an agent edits by name instead of
 * reading the whole file: state, prop, let, shortcut, token, event, enum, struct, style and i18n.
 * @param {string} source
 */
export function readDeclarations(source) {
  const doc = parseShared(source);
  const declarations = {
    component: doc.name ?? null,
    state: [],
    prop: [],
    let: [],
    shortcut: [],
    token: [],
    event: [],
    enum: [],
    struct: [],
    style: [],
    i18n: [],
    use: [],
    design: [],
  };
  const statement = range => rangeText(source, range);
  for (const [name, definition] of Object.entries(doc.stateDefinitions ?? {}))
    declarations.state.push({
      name,
      type: definition.type,
      text: statement(doc.defaultRanges[name]),
    });
  for (const [name, definition] of Object.entries(doc.propDefinitions ?? {}))
    declarations.prop.push({
      name,
      type: definition.type,
      required: definition.required === true,
      text: statement(doc.defaultRanges[name]),
    });
  for (const name of Object.keys(doc.lets ?? {}))
    declarations.let.push({ name, text: statement(doc.defaultRanges[name]) });
  for (const shortcut of doc.shortcuts ?? [])
    declarations.shortcut.push({
      combo: shortcut.key,
      action: shortcut.action,
      text: rangeText(source, { from: shortcut.from, to: shortcut.to }),
    });
  const masked = maskedHeader(source, doc);
  const tokens = tokensBlock(source, masked);
  for (const entry of tokens?.entries ?? [])
    declarations.token.push({ name: entry.name, text: rangeText(source, entry) });
  for (const zone of eventStatements(source, masked)) {
    const text = rangeText(source, zone);
    declarations.event.push({
      name: zone.name,
      params: zone.params,
      text,
    });
  }
  for (const statement of attributeStatements(source, masked))
    declarations[statement.attribute].push({
      reference: statement.reference,
      text: rangeText(source, { from: statement.from, to: statement.to }),
    });
  for (const block of declarationBlocks(source, masked)) {
    const text = rangeText(source, block);
    const entry = { name: block.name, text };
    // These are the only collection values returned from the shared parse.
    if (block.kind === 'enum') entry.variants = structuredClone(doc.enums?.[block.name] ?? []);
    if (block.kind === 'struct') entry.fields = structuredClone(doc.structs?.[block.name] ?? {});
    declarations[block.kind].push(entry);
  }
  return declarations;
}
