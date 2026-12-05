// The textarea owns editing, selection and IME. Its read-only mirror provides syntax
// colours and the measured height of each logical line, including soft-wrapped rows.
const tokens =
  /(\/\/.*$|"(?:\\.|[^"\\])*"?|'(?:\\.|[^'\\])*'?|\b\d+(?:\.\d+)?\b|\b(?:fn|let|for|if|else|return|match|module|function|struct|impl|true|false|continue|break|while|in|yield)\b|[\w$]+(?=\s*\())/g;

const keyword =
  /^(?:fn|let|for|if|else|return|match|module|function|struct|impl|true|false|continue|break|while|in|yield)$/;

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
function inlineStartPadding(style) {
  if (style.paddingInlineStart) return style.paddingInlineStart;
  if (style.paddingLeft) return style.paddingLeft;
  const sides = String(style.padding ?? '')
    .trim()
    .split(/\s+/)
    .filter(Boolean);
  return sides[sides.length === 4 ? 3 : sides.length > 1 ? 1 : 0] ?? '';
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
  const ownPadding = numbered ? inlineStartPadding(input.style) : '';
  if (ownPadding) input.style.paddingInlineStart = `calc(var(--gutter) + ${ownPadding})`;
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
  const scroll = () => {
    mirror.scrollTop = input.scrollTop;
    mirror.scrollLeft = input.scrollLeft;
    gutter.scrollTop = input.scrollTop;
  };
  const measure = () => {
    if (!input.clientWidth) return;
    const style = getComputedStyle(input);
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
    if (numbered) {
      const heights = Array.from(mirror.children, line => line.getBoundingClientRect().height);
      heights.forEach((height, i) => {
        gutter.children[i].style.height = height + 'px';
      });
    }
    scroll();
  };
  const update = () => {
    const lines = (input.value || '').split('\n');
    mirror.replaceChildren();
    gutter.replaceChildren();
    if (numbered) box.style.setProperty('--gutter', String(lines.length).length + 2 + 'ch');
    for (const [index, source] of lines.entries()) {
      const row = document.createElement('div');
      paint(row, source, syntax);
      mirror.append(row);
      if (numbered) {
        const number = document.createElement('div');
        number.textContent = String(index + 1);
        gutter.append(number);
      }
    }
    measure();
  };
  update();
  input.addEventListener('input', update);
  input.addEventListener('scroll', scroll);
  if (typeof ResizeObserver !== 'undefined') new ResizeObserver(measure).observe(input);
  return box;
}
