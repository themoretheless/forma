// The textarea owns editing, selection and IME. Its read-only mirror provides syntax
// colours and the measured height of each logical line, including soft-wrapped rows.
const keywords =
  'fn|let|for|if|else|return|match|module|function|struct|impl|true|false|continue|break|while|in|yield';
const tokens = new RegExp(
  String.raw`(\/\/.*$|"(?:\\.|[^"\\])*"?|'(?:\\.|[^'\\])*'?|\b\d+(?:\.\d+)?\b|\b(?:${keywords})\b|[\w$]+(?=\s*\())`,
  'g',
);
const keyword = new RegExp(`^(?:${keywords})$`);

function paint(line, source, syntax) {
  let offset = 0;
  if (syntax)
    for (const match of source.matchAll(tokens)) {
      const token = document.createElement('span');
      const value = match[0];
      token.className = value.startsWith('//')
        ? 'code-comment'
        : /^["'\d]/.test(value)
          ? 'code-literal'
          : keyword.test(value) || !/^\s*\(/.test(source.slice(match.index + value.length))
            ? 'code-keyword'
            : 'code-function';
      token.textContent = value;
      line.append(source.slice(offset, match.index), token);
      offset = match.index + value.length;
    }
  line.append(source.slice(offset) || (source ? '' : '\u200b'));
}

// The inline-start padding written on the control itself, which would override the stylesheet
// rule that moves the text past the gutter.
function inlineStartPadding(style, direction) {
  if (style.paddingInlineStart) return style.paddingInlineStart;
  const rtl = direction === 'rtl' || style.direction === 'rtl';
  if (rtl ? style.paddingRight : style.paddingLeft)
    return rtl ? style.paddingRight : style.paddingLeft;
  const sides = String(style.padding ?? '')
    .trim()
    .split(/\s+/)
    .filter(Boolean);
  return sides[sides.length === 4 ? (rtl ? 1 : 3) : sides.length > 1 ? 1 : 0] ?? '';
}

export function decorateCodeInput(input) {
  const box = document.createElement('div');
  box.className = 'preview-code-input';
  // The canvas measures the control against the container around this wrapper.
  box.dataset.coordinateProxy = '';
  for (const prop of [
    'width',
    'height',
    'minWidth',
    'minHeight',
    'maxWidth',
    'maxHeight',
    'flex',
    'margin',
    'gridColumn',
    'gridRow',
    'alignSelf',
    'justifySelf',
  ]) {
    if (input.style[prop]) {
      box.style[prop] = input.style[prop];
      input.style[prop] = '';
    }
  }
  const mirror = document.createElement('div');
  mirror.className = 'preview-code-mirror';
  mirror.ariaHidden = 'true';
  const gutter = document.createElement('div');
  gutter.className = 'preview-code-gutter';
  gutter.ariaHidden = 'true';
  const numbered = input.dataset.lineNumbers === 'true';
  const syntax = input.dataset.syntax === 'code';
  gutter.hidden = !numbered;
  if (numbered) {
    const ltrPadding = inlineStartPadding(input.style, 'ltr') || '2px';
    const rtlPadding = inlineStartPadding(input.style, 'rtl') || '2px';
    input.style.setProperty('--forma-padding-ltr', ltrPadding);
    input.style.setProperty('--forma-padding-rtl', rtlPadding);
    input.style.paddingInlineStart = 'calc(var(--gutter) + var(--forma-own-padding, 2px))';
  }
  mirror.dir = input.dir;
  Object.assign(mirror.style, {
    fontFamily: input.style.fontFamily,
    fontSize: input.style.fontSize,
    color: input.style.color,
    whiteSpace: input.wrap === 'off' ? 'pre' : 'pre-wrap',
  });
  if (!syntax) mirror.style.color = 'transparent';
  if (syntax) {
    input.style.caretColor = input.style.color || '#dbe4f6';
    input.style.webkitTextFillColor = 'transparent';
  }
  box.append(input, mirror, gutter);
  const rows = [],
    numbers = [],
    sources = [];
  const scroll = () => {
    mirror.scrollTop = input.scrollTop;
    mirror.scrollLeft = input.scrollLeft;
    gutter.scrollTop = input.scrollTop;
  };
  const measureRows = indices => {
    if (!numbered || !input.clientWidth) return;
    for (const index of indices) {
      numbers[index].style.height = getComputedStyle(rows[index]).height;
    }
  };
  const measure = () => {
    if (!input.clientWidth) return;
    const style = getComputedStyle(input);
    mirror.dir = gutter.dir = style.direction;
    Object.assign(mirror.style, {
      width: input.clientWidth + 'px',
      height: input.clientHeight + 'px',
      top: input.clientTop + 'px',
      left: input.clientLeft + 'px',
      padding: style.padding,
      font: style.font,
      lineHeight: style.lineHeight,
    });
    gutter.style.paddingTop = style.paddingTop;
    gutter.style.paddingBottom = style.paddingBottom;
    gutter.style.top = input.clientTop + 'px';
    gutter.style.height = input.clientHeight + 'px';
    gutter.style.lineHeight = style.lineHeight;
    measureRows(rows.map((_, index) => index));
    scroll();
  };
  const rebuild = lines => {
    rows.length = numbers.length = sources.length = 0;
    mirror.replaceChildren();
    gutter.replaceChildren();
    if (numbered) box.style.setProperty('--gutter', String(lines.length).length + 2 + 'ch');
    for (const [index, source] of lines.entries()) {
      const row = document.createElement('div');
      paint(row, source, syntax);
      mirror.append(row);
      rows.push(row);
      sources.push(source);
      if (numbered) {
        const number = document.createElement('div');
        number.textContent = String(index + 1);
        gutter.append(number);
        numbers.push(number);
      }
    }
  };
  const update = () => {
    const lines = (input.value || '').split('\n');
    if (rows.length !== lines.length) {
      rebuild(lines);
      measure();
      return;
    }
    let first = 0;
    while (first < lines.length && sources[first] === lines[first]) first++;
    let oldLast = rows.length - 1,
      newLast = lines.length - 1;
    while (oldLast >= first && newLast >= first && sources[oldLast] === lines[newLast]) {
      oldLast--;
      newLast--;
    }
    const changed = [];
    for (let index = first; index <= newLast; index++) {
      const source = lines[index];
      rows[index].replaceChildren();
      paint(rows[index], source, syntax);
      sources[index] = source;
      changed.push(index);
    }
    if (
      typeof ResizeObserver === 'undefined' ||
      (input.clientWidth && getComputedStyle(input).direction !== mirror.dir)
    )
      measure();
    else measureRows(changed);
    scroll();
  };
  rebuild((input.value || '').split('\n'));
  measure();
  input.addEventListener('input', update);
  input.addEventListener('scroll', scroll);
  if (typeof ResizeObserver !== 'undefined') new ResizeObserver(measure).observe(input);
  return box;
}
