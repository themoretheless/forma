import { parse, parseShared } from './language.js';
import { containerTypes, intrinsicLength, weight } from './component-layout.js';
import { flowsCoordinates, hasTracks } from './positioning.js';
import { formaStringLiteral } from '../shared/text.js';
// Siblings in the parsed source have ordered, disjoint UTF-16 ranges. Only
// one can contain the offset. Descend into it without indexing the whole file.
export function locateElement(source, start) {
  function find(nodes, parent) {
    let low = 0,
      high = nodes.length;
    while (low < high) {
      const mid = (low + high) >>> 1;
      const node = nodes[mid];
      if (start === node.start) return { node, parent };
      if (start < node.start) high = mid;
      else if (start >= node.end) low = mid + 1;
      else return find(node.children, node);
    }
  }
  const found = find(parseShared(source).nodes, null);
  if (!found) throw Error('Выберите элемент заново');
  return found;
}
const literal = v =>
  typeof v === 'string'
    ? formaStringLiteral(v)
    : Array.isArray(v)
      ? '[' + v.join(', ') + ']'
      : String(v);
// The smallest document that holds a bare control, so a fragment of markup can be parsed, patched
// and measured the same way whether it came from the clipboard or from another container.
const WRAPPER = 'component Clipboard { Frame { ';
// The node types that own a child list in markup. Scroll and Modal are containers although they are not
// one of the layout containers, and a container is the only thing that can take a new child.
export const holdsChildren = node =>
  containerTypes.has(node.type) || ['Scroll', 'Modal'].includes(node.type);
function propertyChanges(source, node, props) {
  const changes = [];
  let added = '';
  for (const [key, value] of Object.entries(props)) {
    const range = node.propertyRanges[key];
    if (range) changes.push({ ...range, insert: literal(value) });
    else added += ` ${key}: ${literal(value)};`;
  }
  if (added) {
    const at = source.indexOf('{', node.start) + 1;
    changes.push({ from: at, to: at, insert: added });
  }
  return changes;
}
function patch(source, node, props) {
  const changes = propertyChanges(source, node, props);
  // Ranges are document offsets. Only copy the text of this control, even when
  // hundreds of replacements are being prepared against the same document.
  const { start, end } = node;
  let insert = source.slice(start, end);
  for (const c of changes.sort((a, b) => b.from - a.from))
    insert = insert.slice(0, c.from - start) + c.insert + insert.slice(c.to - start);
  return { from: start, to: end, insert, start };
}
function applyEdit(source, edit) {
  return source.slice(0, edit.from) + edit.insert + source.slice(edit.to);
}
function checkedEdit(source, edit) {
  parseShared(applyEdit(source, edit));
  return edit;
}
// A move writes a coordinate, so it is possible only where the container reads one. A container
// with tracks places its children in cells instead, and a bare Grid or a Stack gives a written `x`
// nothing to move: the layout puts those children where its own rules say.
export function moveBlock(node, parent, cell) {
  if (!parent || ['Scroll', 'Modal'].includes(node.type)) return 'Перемещайте дочерние контролы';
  if (hasTracks(parent)) return cell ? null : 'Для Grid выберите целевую ячейку';
  if (!flowsCoordinates(parent))
    return `В ${parent.type} положение задаёт раскладка: перенос недоступен`;
  return null;
}
// Build one replacement against the original coordinates. A drag, alignment or
// duplication validates the combined result once, after every member has moved.
export function moveReplacement(source, start, dx, dy, cell, origin = [0, 0]) {
  const { node, parent } = locateElement(source, start);
  const block = moveBlock(node, parent, cell);
  if (block) throw Error(block);
  let props;
  if (hasTracks(parent)) {
    props = node.props.cell
      ? { cell: [cell.row, cell.column] }
      : { row: cell.row, column: cell.column };
  } else {
    for (const axis of ['x', 'y'])
      if (node.props[axis] !== undefined && typeof node.props[axis] !== 'number')
        throw Error('Координата задана выражением: измените её в коде');
    props = {
      x: Math.max(0, Math.round(((node.props.x ?? origin[0]) + dx) * 10) / 10),
      y: Math.max(0, Math.round(((node.props.y ?? origin[1]) + dy) * 10) / 10),
    };
  }
  return patch(source, node, props);
}
export function moveElement(source, start, dx, dy, cell, origin = [0, 0]) {
  return checkedEdit(source, moveReplacement(source, start, dx, dy, cell, origin));
}
// A size is editable only where the layout takes it from the control itself: an expression or
// a flex weight is code the designer wrote on purpose, and a Grid child is sized by its tracks.
export function resizeBlock(node, parent) {
  if (!parent || ['Scroll', 'Modal'].includes(node.type))
    return 'Изменяйте размер дочернего контрола';
  if (parent.props.columns !== undefined || parent.props.rows !== undefined)
    return 'В Grid размер задают треки: перетащите границу сетки';
  for (const key of ['width', 'height']) {
    const value = node.props[key];
    if (intrinsicLength(value)) continue;
    if (weight(value)) return `Размер задан весом: измените ${key} в коде`;
    if (value?.expr !== undefined) return `Размер задан выражением: измените ${key} в коде`;
  }
  return null;
}
// `edges` carries how far each side moved in scene units and `bounds` is the rendered box the
// designer grabbed, so a control that sized itself gets its real size written down instead of a
// guess. The opposite edge anchors the drag, which is why a leading edge moves the coordinate too.
export function resizeElement(source, start, edges, bounds, origin = [0, 0]) {
  const { node, parent } = locateElement(source, start);
  const block = resizeBlock(node, parent);
  if (block) throw Error(block);
  const number = value => (typeof value === 'number' ? value : undefined),
    rounded = value => Math.round(value * 10) / 10;
  const props = {};
  for (const [key, min, max, size, leading, trailing, coordinate, at] of [
    ['width', 'minWidth', 'maxWidth', 2, 'left', 'right', 'x', 0],
    ['height', 'minHeight', 'maxHeight', 3, 'top', 'bottom', 'y', 1],
  ]) {
    const delta = edges[trailing] - edges[leading];
    if (delta)
      props[key] = Math.min(
        number(node.props[max]) ?? Infinity,
        Math.max(1, number(node.props[min]) ?? 1, rounded(bounds[size] + delta)),
      );
    if (edges[leading])
      props[coordinate] = Math.max(
        0,
        rounded((node.props[coordinate] ?? origin[at]) + edges[leading]),
      );
  }
  return checkedEdit(source, patch(source, node, props));
}
const PAD_SIDES = { top: 0, right: 1, bottom: 2, left: 3 };
// Padding handles appear on layout containers and controls whose padding is not bound to code.
export function paddingBlock(node) {
  if (!node) return 'Выберите элемент';
  const val = node.props.padding;
  if (val?.expr !== undefined) return 'Отступ padding задан выражением: измените его в коде';
  if (Array.isArray(val) && val.some(v => typeof v !== 'number'))
    return 'Отступ padding содержит выражение: измените его в коде';
  if (val !== undefined && typeof val !== 'number' && !Array.isArray(val))
    return 'Отступ padding задан выражением: измените его в коде';
  for (const side of Object.keys(PAD_SIDES)) {
    const s = node.props[`padding.${side}`];
    if (s !== undefined && typeof s !== 'number')
      return `Отступ padding.${side} задан выражением: измените его в коде`;
  }
  return null;
}
export function readNodePadding(node) {
  const base = node?.props?.padding;
  const tuple = Array.isArray(base)
    ? base.length === 1
      ? [base[0], base[0], base[0], base[0]]
      : base.length === 2
        ? [base[0], base[1], base[0], base[1]]
        : base.length === 3
          ? [base[0], base[1], base[2], base[1]]
          : [base[0], base[1], base[2], base[3]]
    : typeof base === 'number'
      ? [base, base, base, base]
      : [0, 0, 0, 0];
  return ['top', 'right', 'bottom', 'left'].map((side, i) => {
    const specific = node?.props?.[`padding.${side}`];
    return typeof specific === 'number' ? specific : typeof tuple[i] === 'number' ? tuple[i] : 0;
  });
}
export function editPadding(source, start, side, delta, uniform = false) {
  const { node } = locateElement(source, start);
  const block = paddingBlock(node);
  if (block) throw Error(block);
  const idx = PAD_SIDES[side];
  if (idx === undefined) throw Error('Неизвестная сторона padding');
  const current = readNodePadding(node);
  const rounded = v => Math.max(0, Math.round(v * 10) / 10);
  const nextPad = [...current];
  if (uniform) {
    const v = rounded(current[idx] + delta);
    nextPad[0] = nextPad[1] = nextPad[2] = nextPad[3] = v;
  } else {
    nextPad[idx] = rounded(current[idx] + delta);
  }
  const hasSideProps = ['top', 'right', 'bottom', 'left'].some(
    s => node.propertyRanges?.[`padding.${s}`],
  );
  let props;
  if (!uniform && hasSideProps && !node.propertyRanges?.padding) {
    props = { [`padding.${side}`]: nextPad[idx] };
  } else {
    const [t, r, b, l] = nextPad;
    const val = t === r && r === b && b === l ? t : t === b && r === l ? [t, r] : [t, r, b, l];
    props = { padding: val };
  }
  return checkedEdit(source, patch(source, node, props));
}
export function removeElement(source, start) {
  const { node, parent } = locateElement(source, start);
  if (!parent || ['Scroll', 'Modal'].includes(node.type))
    throw Error('Корневой контейнер нельзя удалить');
  return { from: node.start, to: node.end, insert: '', start: parent.start };
}
export function copyElement(source, start) {
  const { node, parent } = locateElement(source, start);
  if (!parent || ['Scroll', 'Modal'].includes(node.type)) throw Error('Выберите дочерний контрол');
  return source.slice(node.start, node.end);
}
export function insertElement(source, start, text, multiple = false, side = 'auto') {
  const wrapped = WRAPPER + text + ' } }';
  const parsed = parse(wrapped).nodes[0].children;
  if (
    !parsed.length ||
    (!multiple && parsed.length !== 1) ||
    parsed.some(n => ['Frame', 'Scroll', 'Modal'].includes(n.type))
  )
    throw Error('Вставьте один контрол Forma');
  const { node, parent } = locateElement(source, start);
  if ((side === 'inside' || side === 'first') && !holdsChildren(node))
    throw Error('Внутрь можно добавить только контейнер');
  if (side === 'after' && !parent) throw Error('У корневого контейнера нет соседа');
  // `auto` stays the paste rule, where only a real parent can take the node: duplicating a Row
  // must not put the copy inside it. The palette states the intent instead, so adding into a
  // Row never turns into adding next to the Row. `first` is the palette's "insert before the
  // selected child" slot: the marker is the child, and the node goes to the top of its container.
  const container =
    side === 'after'
      ? null
      : side === 'inside' || side === 'first'
        ? node
        : ['Frame', 'Scroll', 'Modal'].includes(node.type)
          ? node
          : parent;
  if (!container && side !== 'after') throw Error('Выберите контейнер');
  const keys = new Set();
  function collectKeys(nodes) {
    for (const n of nodes) {
      if (typeof n.props.key === 'string') keys.add(n.props.key);
      collectKeys(n.children);
    }
  }
  collectKeys(parseShared(source).nodes);
  // Reserve colliding keys in the same reverse document order as a paste.
  // Only the key literals move, so even nested renames use disjoint ranges.
  const renames = [];
  function rename(n) {
    for (let i = n.children.length - 1; i >= 0; i--) rename(n.children[i]);
    if (typeof n.props.key !== 'string') return;
    let key = n.props.key;
    let i = 2;
    while (keys.has(key)) key = n.props.key + '_' + i++;
    keys.add(key);
    // A key that already reads back unchanged is not re-emitted: some nodes carry a structural key
    // the markup never spelled (`slot header {}` lowers to a presenter keyed `header`), and writing
    // it into the block would make the inserted markup invalid.
    if (key !== n.props.key) renames.push(...propertyChanges(wrapped, n, { key }));
  }
  for (let i = parsed.length - 1; i >= 0; i--) rename(parsed[i]);
  const starts = parsed.map(n => n.start);
  const renamed = composeEdits(wrapped, renames, starts);
  return spliceInto(
    source,
    node,
    parent,
    container,
    renamed ? applyEdit(wrapped, renamed).slice(WRAPPER.length, -4) : text,
    side === 'first',
    (renamed?.starts ?? starts).map(offset => offset - WRAPPER.length),
  );
}
// Splice a finished node text into the block the caller picked: `container` is the node that gains
// the child, and a null one means the marker node's own next sibling. The text arrives complete, so
// this only decides where it goes and how it is indented — which is also all a move between two
// containers needs once its own text has been cut out of the block it left.
function spliceInto(source, node, parent, container, text, first = false, offsets = [0]) {
  const at = container === node ? container.end - 1 : node.end;
  // A new node takes the indentation of the block it joins instead of landing at column 0.
  // A copy keeps the column its own line had, so its closing brace shows what to strip.
  const column = index =>
    source.slice(source.lastIndexOf('\n', index - 1) + 1, index).match(/^ */)[0];
  const siblings = container === node ? node.children : (parent?.children ?? []);
  const indent = siblings.length
    ? column(siblings.at(-1).start)
    : column((container ?? node).start) + '    ';
  const lines = text.split('\n'),
    base = lines.length > 1 ? lines.at(-1).match(/^ */)[0] : '';
  const body = lines
    .map((line, index) =>
      line.trim() ? (index ? indent + line.slice(base.length) : indent + line) : '',
    )
    .join('\n');
  function finish(from, to, insert) {
    const start = from + insert.match(/^\s*/)[0].length;
    return checkedEdit(source, {
      from,
      to,
      insert,
      start,
      starts: offsets.map(offset => start + offset),
    });
  }
  // The first slot sits above the container's first child: a child that owns its line says where,
  // and an inline or empty container opens a line right after its brace like the designer does.
  if (container === node && first) {
    const child = siblings[0];
    const open = source.indexOf('{', node.start);
    if (open < 0 || (child && open > child.start))
      throw Error('У контейнера не найдено открывающей скобки');
    const childLine = child ? source.lastIndexOf('\n', child.start - 1) + 1 : -1;
    const ownsLine = child ? /^[ \t]*$/.test(source.slice(childLine, child.start)) : false;
    const fromFirst = ownsLine ? childLine : open + 1;
    const insertFirst = ownsLine ? body + '\n' : '\n' + body + '\n' + column(node.start);
    return finish(fromFirst, fromFirst, insertFirst);
  }
  const pad = container === node ? column(at) : '';
  let from = at,
    insert;
  if (container !== node) {
    insert = '\n' + body + (/\S/.test(source[at]) ? '\n' + indent : '');
  } else if (pad === source.slice(source.lastIndexOf('\n', at - 1) + 1, at)) {
    // The closing brace has a line of its own, so the new node takes the line above it.
    from = at - pad.length;
    insert = body + '\n' + pad;
  } else if (lines.length > 1) {
    insert = '\n' + body + '\n' + column(node.start);
  }
  // A container written on one line keeps that shape for a control written on one line.
  else {
    const head = /^\s/.test(source[at - 1]) ? '' : ' ';
    insert = head + body.trim() + ' ';
  }
  return finish(from, at, insert);
}
export function gridCell(grid, x, y) {
  const track = (sizes, value, gap) => {
    let edge = 0;
    for (let i = 0; i < sizes.length; i++) {
      edge += sizes[i] + gap;
      if (value < edge) return i + 1;
    }
    return sizes.length;
  };
  return {
    column: track(grid.columns, x - grid.bounds[0], grid.gap[1]),
    row: track(grid.rows, y - grid.bounds[1], grid.gap[0]),
  };
}
export function reorderElement(source, start, direction) {
  if (direction !== -1 && direction !== 1) throw Error('Направление: выше или ниже');
  const { node, parent } = locateElement(source, start);
  if (!parent || ['Scroll', 'Modal'].includes(node.type)) throw Error('Выберите дочерний контрол');
  const index = parent.children.indexOf(node),
    other = parent.children[index + direction];
  if (!other) return null;
  const first = direction < 0 ? other : node,
    last = direction < 0 ? node : other;
  const gap = source.slice(first.end, last.start),
    a = source.slice(first.start, first.end),
    b = source.slice(last.start, last.end);
  const insert = b + gap + a;
  const next = source.slice(0, first.start) + insert + source.slice(last.end);
  parseShared(next);
  return {
    from: first.start,
    to: last.end,
    insert,
    start: direction < 0 ? first.start : first.start + b.length + gap.length,
  };
}
// A drag across the tree can land several slots away, so this moves a node to an arbitrary
// position among its own siblings instead of trading places with a neighbour. Every sibling keeps
// its own text and takes the whitespace of the slot it lands in, which is what an ordering change
// must do: a control's inner lines are indented for its parent, and all siblings share that level.
export function moveAmongSiblings(source, start, targetStart, side) {
  if (side !== 'before' && side !== 'after') throw Error('Опустите контрол до или после соседа');
  const { node, parent } = locateElement(source, start);
  if (!parent) throw Error('Перемещайте дочерний контрол');
  // One parse for both ends, so a target from another parent simply is not in this list.
  const siblings = parent.children,
    from = siblings.indexOf(node),
    to = siblings.findIndex(n => n.start === targetStart);
  if (to < 0) throw Error('Переместите контрол среди его соседей');
  if (from === to) return null;
  const texts = siblings.map(n => source.slice(n.start, n.end));
  const gaps = siblings.slice(1).map((n, i) => source.slice(siblings[i].end, n.start));
  const order = siblings.map((_, index) => index).filter(index => index !== from);
  order.splice(order.indexOf(to) + (side === 'after' ? 1 : 0), 0, from);
  const block = order.map((index, slot) => texts[index] + (gaps[slot] ?? '')).join(''),
    first = siblings[0].start,
    last = siblings.at(-1).end;
  if (block === source.slice(first, last)) return null;
  const next = source.slice(0, first) + block + source.slice(last);
  parseShared(next);
  // The moved block starts where its own text begins inside the rewritten sibling run.
  let offset = 0;
  for (let slot = 0; slot < order.indexOf(from); slot++)
    offset += texts[order[slot]].length + (gaps[slot] ?? '').length;
  return { from: first, to: last, insert: block, start: first + offset };
}
// The point a container reads its child by, written into the text that is about to join it. A
// coordinate the designer bound to an expression stays theirs: a drop must not overwrite code with
// the number the canvas happened to measure.
function rewriteCoords(source, node, coords) {
  const props = {};
  for (const [key, axis] of [
    ['x', 0],
    ['y', 1],
  ]) {
    const value = node.props[key];
    if (value === undefined || typeof value === 'number')
      props[key] = Math.max(0, Math.round(coords[axis] * 10) / 10);
  }
  return patch(source, node, props).insert;
}
// A control that leaves one container for another travels as its own text: cut out of the sibling
// run it stood in, then spliced into the block it joins, where it takes that block's indentation.
// `coords` is the point the drop aimed at, in the receiving container's own space; a container that
// places its children itself gets none, because it reads no coordinate.
export function moveIntoContainer(source, start, targetStart, coords = null) {
  const { node, parent } = locateElement(source, start);
  if (!parent || ['Scroll', 'Modal'].includes(node.type))
    throw Error('Перемещайте дочерний контрол');
  const target = locateElement(source, targetStart).node;
  if (!holdsChildren(target)) throw Error('Внутрь можно добавить только контейнер');
  if (start === targetStart) throw Error('Контрол не может принять самого себя');
  for (const stack = [...(node.children ?? [])]; stack.length;) {
    const child = stack.pop();
    if (child.start === targetStart)
      throw Error('Нельзя перенести контрол в его собственный потомок');
    stack.push(...(child.children ?? []));
  }
  // The cut takes the whitespace that held the node off its block too, so the run it leaves has no
  // gap where the control used to stand — and it stops at the parent's own brace.
  const moved = coords ? rewriteCoords(source, node, coords) : source.slice(node.start, node.end);
  let cut = node.start;
  const open = source.indexOf('{', parent.start) + 1;
  while (cut > open && /\s/.test(source[cut - 1])) cut--;
  const before = source.slice(0, cut) + source.slice(node.end),
    delta = node.end - cut;
  const at = targetStart > node.end ? targetStart - delta : targetStart;
  const holder = locateElement(before, at);
  const change = spliceInto(before, holder.node, holder.parent, holder.node, moved);
  const next = before.slice(0, change.from) + change.insert + before.slice(change.to);
  if (next === source) return null;
  // Both edits are reported as one transaction: the smallest span whose replacement turns the source
  // into the result, which is what keeps the editor's own selection offsets meaningful.
  let from = 0;
  while (from < next.length && source[from] === next[from]) from++;
  let trim = 0;
  while (
    trim < Math.min(source.length, next.length) - from &&
    source[source.length - 1 - trim] === next[next.length - 1 - trim]
  )
    trim++;
  return {
    from,
    to: source.length - trim,
    insert: next.slice(from, next.length - trim),
    start: change.start,
    starts: [change.start],
  };
}
// A group is a container of its own, so a designer can move, align and resize a set of controls as one
// thing. Grouping freezes what the canvas shows: the new `Frame` takes the box the members cover
// together, told in the corner of the container they stand in, and each member keeps the point it was
// drawn at by carrying it from the group's own corner. Both boxes come from the scene because a member
// the *layout* placed has no coordinate in the markup to inherit — a group that wrote none would
// restack its content into the new panel's own flow.
export function groupElements(source, starts, box = null, coords = null) {
  const ordered = [...new Set(starts)].sort((a, b) => a - b);
  if (ordered.length < 2) throw Error('Выберите хотя бы два контрола');
  if (!box || !coords)
    throw Error('Группировка берёт положение с холста: выберите контролы на нём');
  const picked = ordered.map(start => locateElement(source, start));
  const [{ parent }] = picked;
  if (!parent) throw Error('Группируйте дочерние контролы');
  if (picked.some(p => p.parent !== parent)) throw Error('Группируйте контролы одного контейнера');
  if (picked.some(p => ['Scroll', 'Modal'].includes(p.node.type)))
    throw Error('Скроллящийся лист не группуют');
  if (hasTracks(parent)) throw Error('В Grid группировка недоступна: положение задают ячейки');
  if (!flowsCoordinates(parent))
    throw Error(`В ${parent.type} положение задаёт раскладка: группировка недоступна`);
  for (const { node } of picked) {
    if (!coords.has(node.start)) throw Error('Группируйте контролы, которые рисует холст');
    for (const axis of ['x', 'y']) {
      const value = node.props[axis];
      if (value !== undefined && typeof value !== 'number')
        throw Error('Координата задана выражением: соберите группу в коде');
    }
  }
  const first = picked[0].node;
  const column = index =>
    source.slice(source.lastIndexOf('\n', index - 1) + 1, index).match(/^ */)[0];
  const pad = column(first.start),
    inner = pad + '    ';
  const rounded = value => Math.max(0, Math.round(value * 10) / 10);
  // A member takes the point the canvas drew it at, counted from the group's own corner; an axis the
  // designer bound to an expression is refused above, so none of their code is overwritten here.
  const children = picked
    .map(({ node }) =>
      rewriteCoords(
        source,
        node,
        coords.get(node.start).map((value, axis) => value - box[axis]),
      ),
    )
    // Every member is indented one level deeper than it stood, which is the shape the designer would
    // have written by hand for the same panel.
    .map(text =>
      text
        .split('\n')
        .map((line, index) => (index && line ? `    ${line}` : line))
        .join('\n'),
    );
  const head = [`x: ${rounded(box[0])}; y: ${rounded(box[1])};`];
  // A box the scene could not measure is left out rather than written as a collapsed panel.
  if (rounded(box[2]) >= 1 && rounded(box[3]) >= 1)
    head.push(`width: ${rounded(box[2])}; height: ${rounded(box[3])};`);
  const text = [
    'Frame {',
    ...head.map(prop => inner + prop),
    inner + children.join('\n' + inner),
    pad + '}',
  ].join('\n');
  // The first member's own span becomes the container and the rest leave the block they stood in,
  // taking the whitespace that held them off it, which is what keeps the siblings' lines intact.
  const open = source.indexOf('{', parent.start) + 1;
  const changes = picked.map(({ node }) => {
    if (node === first)
      return { from: first.start, to: first.end, insert: text, start: first.start };
    let cut = node.start;
    while (cut > open && /\s/.test(source[cut - 1])) cut--;
    return { from: cut, to: node.end, insert: '', start: cut };
  });
  return mergeEdits(source, changes);
}
export function editElements(source, starts, operation) {
  const ordered = [...new Set(starts)].sort((a, b) => a - b);
  return mergeEdits(source, ordered.map(start => operation(start)).filter(Boolean));
}
// Merge independent edits into a single validated transaction. Element edits
// select the inserted nodes. Property edits keep the given controls selected.
export function mergeEdits(source, edits, selection = null) {
  const edit = composeEdits(source, edits, selection);
  return edit && checkedEdit(source, edit);
}
// A clipboard fragment is only part of a document. Its enclosing paste
// validates the completed source after placing and indenting the fragment.
function composeEdits(source, edits, selection) {
  if (!edits.length) return null;
  const changes = [...edits].sort((a, b) => a.from - b.from);
  const from = changes[0].from;
  const pieces = [];
  let to = from;
  for (const change of changes) {
    if (change.from < to) throw Error('Выбирайте элементы одного уровня');
    pieces.push(source.slice(to, change.from), change.insert);
    to = change.to;
  }
  // Both ends are ordered for disjoint ranges. An insertion exactly at a
  // boundary shifts the selection there as well. Query only in source order.
  let passed = 0,
    shift = 0;
  function shiftAt(offset) {
    while (passed < changes.length && changes[passed].to <= offset) {
      const prior = changes[passed++];
      shift += prior.insert.length - (prior.to - prior.from);
    }
    return shift;
  }
  const starts = [];
  if (selection) {
    // A parent can declare the property after a child. Relocate by the node
    // offsets, independently of property order, then restore selection order.
    const targets = selection.map((start, index) => ({ start, index }));
    for (const { start, index } of targets.sort((a, b) => a.start - b.start))
      starts[index] = start + shiftAt(start);
  } else {
    for (const change of changes)
      if (change.insert.length) starts.push(change.start + shiftAt(change.from));
  }
  return {
    from,
    to,
    insert: pieces.join(''),
    starts,
    start: selection ? changes[0].start : (starts[0] ?? changes[0].start),
  };
}
export function copyElements(source, starts) {
  return [...new Set(starts)]
    .sort((a, b) => a - b)
    .map(start => copyElement(source, start))
    .join('\n');
}
export function insertElements(source, start, text) {
  return insertElement(source, start, text, true);
}
const PLACEMENT_PROPS = new Set([
  'key',
  'x',
  'y',
  'cell',
  'row',
  'column',
  'row.span',
  'column.span',
]);
export function extractElement(source, start, componentName) {
  const name = String(componentName ?? '').trim();
  if (!/^[A-Z][A-Za-z0-9_]*$/.test(name))
    throw Error(
      'Имя компонента должно начинаться с заглавной латинской буквы (например, MyButton)',
    );
  const { node, parent } = locateElement(source, start);
  if (!parent || ['Scroll', 'Modal'].includes(node.type))
    throw Error('Выберите дочерний элемент для вынесения в компонент');
  const column = index =>
    source.slice(source.lastIndexOf('\n', index - 1) + 1, index).match(/^ */)[0];
  const pad = column(node.start),
    inner = pad + '    ';
  let componentSource, instanceText;
  if (holdsChildren(node)) {
    const raw = source.slice(node.start, node.end);
    const lines = raw.split('\n'),
      base = lines.length > 1 ? lines.at(-1).match(/^ */)[0] : '';
    const reindented = lines
      .map((line, index) =>
        line.trim()
          ? '    ' + (index && line.startsWith(base) ? line.slice(base.length) : line.trimStart())
          : line,
      )
      .join('\n');
    componentSource = `component ${name} {\n${reindented}\n}\n`;
    parse(componentSource);
    const kept = [];
    for (const [k, range] of Object.entries(node.propertyRanges ?? {})) {
      if (PLACEMENT_PROPS.has(k) || k === 'width' || k === 'height')
        kept.push(`${k}: ${source.slice(range.from, range.to).trim()};`);
    }
    instanceText = kept.length
      ? `${name} {\n${kept.map(line => inner + line).join('\n')}\n${pad}}`
      : `${name} { }`;
  } else {
    const defLines = [],
      instLines = [];
    for (const [k, range] of Object.entries(node.propertyRanges ?? {})) {
      const valText = source.slice(range.from, range.to).trim();
      if (PLACEMENT_PROPS.has(k)) instLines.push(`${k}: ${valText};`);
      else {
        defLines.push(`    ${k}: ${valText};`);
        if (k === 'width' || k === 'height') instLines.push(`${k}: ${valText};`);
      }
    }
    for (const [ev, action] of Object.entries(node.events ?? {})) {
      const args = (node.eventArgExpressions?.[ev] ?? node.eventArgs?.[ev] ?? [])
        .map(a => a?.expr ?? literal(a))
        .join(', ');
      instLines.push(`${ev} -> ${action}(${args});`);
    }
    for (const [prop, bind] of Object.entries(node.bindings ?? {})) {
      instLines.push(`${prop} <=> ${bind};`);
    }
    const body = defLines.length ? `\n${defLines.join('\n')}\n` : ' ';
    componentSource = `component ${name} : ${node.type} {${body}}\n`;
    parse(componentSource);
    instanceText = instLines.length
      ? `${name} {\n${instLines.map(line => inner + line).join('\n')}\n${pad}}`
      : `${name} { }`;
  }
  const next = source.slice(0, node.start) + instanceText + source.slice(node.end);
  parseShared(next);
  return {
    from: node.start,
    to: node.end,
    insert: instanceText,
    start: node.start,
    starts: [node.start],
    componentName: name,
    componentPath: `components/${name}.ui`,
    componentSource,
  };
}
