// The textarea owns editing, selection and IME. Its read-only mirror provides syntax
// colours and the measured height of each logical line, including soft-wrapped rows.
const keywords =
  'fn|let|for|if|else|return|match|module|function|struct|impl|true|false|continue|break|while|in|yield';
const tokens = new RegExp(
  String.raw`(\/\/.*$|"(?:\\.|[^"\\])*"?|'(?:\\.|[^'\\])*'?|\b\d+(?:\.\d+)?\b|\b(?:${keywords})\b|[\w$]+(?=\s*\())`,
  'g',
);
const keyword = new RegExp(`^(?:${keywords})$`);

// Markdown preview mirror: line-oriented, mirrors the native tokenizer-markdown palette
// (frontmatter, fences, headings, lists, tables, code spans, strong/emphasis, links, HTML).
const MD_INLINE = new RegExp(
  String.raw`(\`[^\`\n]*\`)|(\*\*[^*]+\*\*|__[^_]+__)|(\*[^*\s][^*]*\*|_[^_\s][^_]*_)|(~~[^~]+~~)|(!\[[^\]]*\]\([^)]*\))|(\[[^\]]*\]\([^)]*\))|(<(?:https?:\/\/|mailto:)[^>]+>)|(<\/?[A-Za-z][^>]*>)`,
  'g',
);
const appendText = (row, text, cls) => {
  if (!text) return;
  if (!cls) {
    row.append(text);
    return;
  }
  const span = document.createElement('span');
  span.className = cls;
  span.textContent = text;
  row.append(span);
};
function paintMarkdownInline(row, source) {
  let offset = 0;
  for (const match of source.matchAll(MD_INLINE)) {
    if (match.index > offset) row.append(source.slice(offset, match.index));
    const value = match[0];
    let cls = 'md-strong';
    if (match[1]) cls = 'md-code';
    else if (match[2] || match[3]) cls = 'md-strong';
    else if (match[4]) cls = 'md-muted';
    else if (match[5]) cls = 'md-warn';
    else if (match[6] || match[7]) cls = 'md-link';
    else if (match[8]) cls = 'md-warn';
    appendText(row, value, cls);
    offset = match.index + value.length;
  }
  if (offset < source.length) row.append(source.slice(offset));
}
function paintMarkdownLine(row, source, state) {
  const fence = source.match(/^\s*(`{3,}|~{3,})(.*)$/);
  if (state.line === 0 && /^---\s*$/.test(source)) {
    state.frontMatter = true;
    appendText(row, source, 'md-muted');
    state.line++;
    return;
  }
  if (state.frontMatter) {
    if (/^---\s*$/.test(source)) {
      state.frontMatter = false;
      appendText(row, source, 'md-muted');
    } else appendText(row, source, 'md-fm');
    state.line++;
    return;
  }
  if (state.fence) {
    if (/^\s*(`{3,}|~{3,})\s*$/.test(source)) {
      state.fence = null;
      appendText(row, source, 'md-muted');
    } else appendText(row, source, 'md-code');
    state.line++;
    return;
  }
  if (fence) {
    state.fence = fence[1];
    appendText(row, fence[1], 'md-muted');
    appendText(row, fence[2], 'md-code');
    state.line++;
    return;
  }
  if (/^\s{0,3}([-*_])(\s*\1){2,}\s*$/.test(source)) {
    appendText(row, source, 'md-marker');
    state.line++;
    return;
  }
  let match = source.match(/^(\s{0,3})(#{1,6})(\s+)(.*)$/);
  if (match) {
    appendText(row, match[1], '');
    appendText(row, match[2], 'md-marker');
    appendText(row, match[3], '');
    appendText(row, match[4], 'md-heading');
    state.line++;
    return;
  }
  match = source.match(/^(\s{0,3}(?:>\s?)+)(.*)$/);
  if (match) {
    appendText(row, match[1], 'md-muted');
    paintMarkdownInline(row, match[2]);
    state.line++;
    return;
  }
  match = source.match(/^(\s*)([-*+]|\d+[.)])(\s+)(.*)$/);
  if (match) {
    appendText(row, match[1], '');
    appendText(row, match[2], 'md-marker');
    appendText(row, match[3], '');
    paintMarkdownInline(row, match[4]);
    state.line++;
    return;
  }
  if (source.includes('|')) {
    const parts = source.split('|');
    const delimiter = /^\s*:?-{1,}:?\s*$/.test(parts[0] ?? '') && parts.length > 1;
    parts.forEach((part, index) => {
      if (index > 0) appendText(row, '|', 'md-muted');
      if (!part) return;
      if (delimiter || /^\s*:?-+:?\s*$/.test(part)) appendText(row, part, 'md-muted');
      else paintMarkdownInline(row, part);
    });
    state.line++;
    return;
  }
  paintMarkdownInline(row, source);
  state.line++;
}

function paint(line, source, syntax, mdState) {
  if (syntax === 'markdown') {
    paintMarkdownLine(line, source, mdState);
    return;
  }
  let offset = 0;
  if (syntax === 'code')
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
  const syntax =
    input.dataset.syntax === 'markdown'
      ? 'markdown'
      : input.dataset.syntax === 'code'
        ? 'code'
        : null;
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
    const mdState = syntax === 'markdown' ? { line: 0, frontMatter: false, fence: null } : null;
    for (const [index, source] of lines.entries()) {
      const row = document.createElement('div');
      paint(row, source, syntax, mdState);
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
    if (syntax === 'markdown') {
      rebuild(lines);
      measure();
      return;
    }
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

// Markdown mirror also handles syntax: "markdown" (tokenizer-markdown parity).
