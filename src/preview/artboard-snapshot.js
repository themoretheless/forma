// @ts-check
// `preview_snapshot` needs the pixels of the artboard, not of the browser window, and the HTML
// preview is DOM: the frame is cloned with its computed styles, wrapped into an SVG `foreignObject`,
// drawn into a canvas and returned as a PNG data URL. System fonts resolve inside the SVG image, so
// the shot keeps the design's text without embedding font files; what it cannot carry is external
// resources (remote images), which the preview does not use.
const COPIED = [
  'display',
  'position',
  'flexDirection',
  'flexWrap',
  'flexGrow',
  'flexShrink',
  'flexBasis',
  'alignItems',
  'alignSelf',
  'justifyContent',
  'gap',
  'rowGap',
  'columnGap',
  'gridTemplateColumns',
  'gridTemplateRows',
  'boxSizing',
  'width',
  'height',
  'minWidth',
  'minHeight',
  'maxWidth',
  'maxHeight',
  'paddingTop',
  'paddingRight',
  'paddingBottom',
  'paddingLeft',
  'marginTop',
  'marginRight',
  'marginBottom',
  'marginLeft',
  'top',
  'right',
  'bottom',
  'left',
  'overflow',
  'overflowX',
  'overflowY',
  'background',
  'backgroundColor',
  'backgroundImage',
  'backgroundSize',
  'backgroundPosition',
  'backgroundRepeat',
  'color',
  'fontFamily',
  'fontSize',
  'fontWeight',
  'fontStyle',
  'lineHeight',
  'letterSpacing',
  'textTransform',
  'textAlign',
  'textDecoration',
  'whiteSpace',
  'wordBreak',
  'textOverflow',
  'opacity',
  'borderWidth',
  'borderStyle',
  'borderColor',
  'borderRadius',
  'boxShadow',
  'transform',
  'transformOrigin',
  'zIndex',
  'visibility',
  'objectFit',
  'verticalAlign',
  'cursor',
  'listStyle',
  'outline',
];
const MAX_SCALE = 4;

/**
 * The artboard the preview shows: the primary pane's root frame, or the first frame on the canvas
 * when the split preview puts the entry into another pane.
 * @param {Document} doc
 */
export function artboardFrame(doc = document) {
  return (
    doc.querySelector('.preview-group-primary .ui-node.frame') ??
    doc.querySelector('.ui-node.frame')
  );
}
/**
 * The legacy vector renderer paints the scene into a canvas instead of a DOM frame, so that canvas is
 * the artboard there. The biggest one is the scene: the rest are the individual controls.
 * @param {Document} doc
 */
export function artboardCanvas(doc = document) {
  const host = doc.querySelector('#preview') ?? doc;
  let best = null;
  const canvases = host.querySelectorAll
    ? host.querySelectorAll('.forma-vector-host > canvas')
    : [];
  for (const canvas of canvases) {
    if (!canvas.width || !canvas.height) continue;
    if (!best || canvas.width * canvas.height > best.width * best.height) best = canvas;
  }
  return best;
}
/**
 * The document handed to the canvas: sized to the artboard and isolated from the Studio stylesheet,
 * because every value it needs has been copied inline.
 * @param {number} width
 * @param {number} height
 * @param {string} html
 */
export function snapshotSvg(width, height, html) {
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" width="${Math.max(1, Math.round(width))}" ` +
    `height="${Math.max(1, Math.round(height))}">` +
    `<foreignObject width="100%" height="100%">${html}</foreignObject></svg>`
  );
}
function inlineClone(frame) {
  const clone = frame.cloneNode(true);
  const pairs = [[frame, clone]];
  for (let index = 0; index < pairs.length; index++) {
    const [source, target] = pairs[index];
    const computed = getComputedStyle(source);
    for (const property of COPIED) {
      const value = computed.getPropertyValue(property);
      if (value) target.style.setProperty(property, value);
    }
    // The inspector's own handles and the node's data attributes mean nothing inside the image.
    target.removeAttribute('data-start');
    target.removeAttribute('data-key');
    const sources = source.children;
    const targets = target.children;
    for (let child = 0; child < sources.length; child++)
      pairs.push([sources[child], targets[child]]);
  }
  clone.style.transform = 'none';
  return clone;
}
function loadImage(url) {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => reject(Error('Артборд не отрисовался в картинку'));
    image.src = url;
  });
}
/**
 * The legacy vector artboard is already pixels: they are copied into a scaled canvas. A GPU canvas
 * that refuses `toDataURL` is reported instead of returning a blank shot.
 */
async function snapshotCanvas(source, scale, doc) {
  const factor = Math.min(MAX_SCALE, Math.max(0.25, Number(scale) || 1));
  let dataUrl;
  try {
    dataUrl = source.toDataURL('image/png');
  } catch (error) {
    throw Error(
      `Векторный рендерер не отдаёт пиксели: переключите превью на html (${error.message})`,
    );
  }
  if (!dataUrl || dataUrl === 'data:,') throw Error('Векторный рендерер вернул пустой кадр');
  const width = Math.max(1, Math.round(source.width * factor));
  const height = Math.max(1, Math.round(source.height * factor));
  if (factor === 1) return { dataUrl, width: source.width, height: source.height, scale: factor };
  const canvas = doc.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext('2d');
  if (!context) throw Error('Канвас недоступен в этом браузере');
  const image = await loadImage(dataUrl);
  context.drawImage(image, 0, 0, width, height);
  return { dataUrl: canvas.toDataURL('image/png'), width, height, scale: factor };
}
/**
 * Renders the artboard to a PNG data URL. `scale` multiplies the pixel size without changing layout,
 * which is how a 1440-wide frame becomes a 2× shot for review.
 * @param {{ frame?: Element, scale?: number, doc?: Document }} [options]
 */
export async function snapshotArtboard({ frame, scale = 1, doc = document } = {}) {
  const target = frame ?? artboardFrame(doc);
  if (!target) {
    const artboard = artboardCanvas(doc);
    if (!artboard) throw Error('Артборд не найден: откройте компонент в предпросмотре');
    return snapshotCanvas(artboard, scale, doc);
  }
  // The layout size, not the on-screen rectangle: the Studio canvas is zoomable, and a review shot
  // has to be the same pixels at every zoom. A frame that is not laid out yet falls back to it.
  const layoutWidth =
    'offsetWidth' in target && typeof target.offsetWidth === 'number' ? target.offsetWidth : 0;
  const layoutHeight =
    'offsetHeight' in target && typeof target.offsetHeight === 'number' ? target.offsetHeight : 0;
  const fallback = layoutWidth && layoutHeight ? null : target.getBoundingClientRect();
  const width = Math.max(1, Math.round(layoutWidth || fallback?.width || 0));
  const height = Math.max(1, Math.round(layoutHeight || fallback?.height || 0));
  const factor = Math.min(MAX_SCALE, Math.max(0.25, Number(scale) || 1));
  const wrapper = doc.createElement('div');
  wrapper.setAttribute('xmlns', 'http://www.w3.org/1999/xhtml');
  wrapper.style.cssText = `width:${width}px;height:${height}px;overflow:hidden;`;
  wrapper.append(inlineClone(target));
  const svg = snapshotSvg(width, height, new XMLSerializer().serializeToString(wrapper));
  const image = await loadImage(`data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`);
  const canvas = doc.createElement('canvas');
  canvas.width = Math.round(width * factor);
  canvas.height = Math.round(height * factor);
  const context = canvas.getContext('2d');
  if (!context) throw Error('Канвас недоступен в этом браузере');
  const background = getComputedStyle(target).backgroundColor;
  if (background && background !== 'rgba(0, 0, 0, 0)' && background !== 'transparent') {
    context.fillStyle = background;
    context.fillRect(0, 0, canvas.width, canvas.height);
  }
  context.drawImage(image, 0, 0, canvas.width, canvas.height);
  const dataUrl = canvas.toDataURL('image/png');
  return { dataUrl, width: canvas.width, height: canvas.height, scale: factor };
}
